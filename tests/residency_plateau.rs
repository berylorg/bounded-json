use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use bounded_json::{ContainerKind, Event, Parser, Progress, ScalarKind};

const WINDOW_BYTES: usize = 64 * 1024;
const SMOKE_SCALAR_BYTES: u64 = 8 * 1024 * 1024 + 17;
const STRESS_SCALAR_BYTES: u64 = 2 * 1024 * 1024 * 1024 + 17;
const SMOKE_MEMBERS: u64 = 20_000;
const STRESS_MEMBERS: u64 = 1_000_000;

static REPEATED_A: [u8; WINDOW_BYTES] = [b'a'; WINDOW_BYTES];
static REPEATED_ZERO: [u8; WINDOW_BYTES] = [b'0'; WINDOW_BYTES];
static REPEATED_SPACE: [u8; WINDOW_BYTES] = [b' '; WINDOW_BYTES];

struct TrackingAllocator;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOCATION_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if TRACKING.load(Ordering::Relaxed) && !pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if TRACKING.load(Ordering::Relaxed) && !pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if TRACKING.load(Ordering::Relaxed) && !pointer.is_null() {
            ALLOCATION_CALLS.fetch_add(1, Ordering::Relaxed);
        }
        pointer
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

struct AllocationGuard;

impl AllocationGuard {
    fn begin() -> Self {
        ALLOCATION_CALLS.store(0, Ordering::Relaxed);
        assert!(!TRACKING.swap(true, Ordering::SeqCst));
        Self
    }

    fn finish(self) -> usize {
        TRACKING.store(false, Ordering::SeqCst);
        ALLOCATION_CALLS.load(Ordering::Relaxed)
    }
}

impl Drop for AllocationGuard {
    fn drop(&mut self) {
        TRACKING.store(false, Ordering::SeqCst);
    }
}

fn parse_repeated_string(body_bytes: u64, output: &mut [u8; WINDOW_BYTES]) {
    let mut parser = Parser::<1>::new();
    let start = parser.advance(b"\"", output, false).unwrap();
    assert_eq!(start.consumed(), 1);
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::String))
    );

    let mut remaining = body_bytes;
    while remaining != 0 {
        let take = usize::try_from(remaining.min(WINDOW_BYTES as u64)).unwrap();
        let step = parser.advance(&REPEATED_A[..take], output, false).unwrap();
        assert_eq!(step.consumed(), take);
        assert_eq!(step.produced(), take);
        assert_eq!(
            step.progress(),
            Progress::Event(Event::ScalarFragment(ScalarKind::String))
        );
        assert_eq!(&output[..take], &REPEATED_A[..take]);
        remaining -= take as u64;
    }

    let end = parser.advance(b"\"", output, true).unwrap();
    assert_eq!(end.consumed(), 1);
    assert_eq!(
        end.progress(),
        Progress::Event(Event::ScalarEnd(ScalarKind::String))
    );
    let complete = parser.advance(&[], output, true).unwrap();
    assert_eq!(complete.progress(), Progress::Complete);
    assert_eq!(parser.position().offset(), body_bytes + 2);
}

fn parse_repeated_number(number_bytes: u64, output: &mut [u8; WINDOW_BYTES]) {
    assert!(number_bytes >= 1);
    let mut parser = Parser::<1>::new();
    let start = parser.advance(b"1", output, false).unwrap();
    assert_eq!(start.consumed(), 0);
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ScalarStart(ScalarKind::Number))
    );

    let first = parser.advance(b"1", output, false).unwrap();
    assert_eq!(first.consumed(), 1);
    assert_eq!(first.produced(), 1);
    assert_eq!(
        first.progress(),
        Progress::Event(Event::ScalarFragment(ScalarKind::Number))
    );
    assert_eq!(output[0], b'1');

    let mut remaining = number_bytes - 1;
    while remaining != 0 {
        let take = usize::try_from(remaining.min(WINDOW_BYTES as u64)).unwrap();
        let step = parser
            .advance(&REPEATED_ZERO[..take], output, false)
            .unwrap();
        assert_eq!(step.consumed(), take);
        assert_eq!(step.produced(), take);
        assert_eq!(
            step.progress(),
            Progress::Event(Event::ScalarFragment(ScalarKind::Number))
        );
        assert_eq!(&output[..take], &REPEATED_ZERO[..take]);
        remaining -= take as u64;
    }

    let end = parser.advance(&[], output, true).unwrap();
    assert_eq!(
        end.progress(),
        Progress::Event(Event::ScalarEnd(ScalarKind::Number))
    );
    let complete = parser.advance(&[], output, true).unwrap();
    assert_eq!(complete.progress(), Progress::Complete);
    assert_eq!(parser.position().offset(), number_bytes);
}

fn parse_repeated_whitespace(whitespace_bytes: u64, output: &mut [u8; WINDOW_BYTES]) {
    let mut parser = Parser::<1>::new();
    let root = parser.advance(b"null", output, false).unwrap();
    assert_eq!(root.consumed(), 4);
    assert_eq!(root.progress(), Progress::Event(Event::Null));

    let mut remaining = whitespace_bytes;
    while remaining != 0 {
        let take = usize::try_from(remaining.min(WINDOW_BYTES as u64)).unwrap();
        let step = parser
            .advance(&REPEATED_SPACE[..take], output, false)
            .unwrap();
        assert_eq!(step.consumed(), take);
        assert_eq!(step.produced(), 0);
        assert_eq!(step.progress(), Progress::NeedInput);
        remaining -= take as u64;
    }

    let complete = parser.advance(&[], output, true).unwrap();
    assert_eq!(complete.progress(), Progress::Complete);
    assert_eq!(parser.position().offset(), whitespace_bytes + 4);
}

fn parse_broad_array(members: u64, output: &mut [u8; WINDOW_BYTES]) {
    assert!(members >= 1);
    let mut parser = Parser::<1>::new();
    let start = parser.advance(b"[", output, false).unwrap();
    assert_eq!(
        start.progress(),
        Progress::Event(Event::ContainerStart(ContainerKind::Array))
    );

    for _ in 1..members {
        let value = parser.advance(b"null,", output, false).unwrap();
        assert_eq!(value.consumed(), 4);
        assert_eq!(value.progress(), Progress::Event(Event::Null));
        let comma = parser.advance(b",", output, false).unwrap();
        assert_eq!(comma.consumed(), 1);
        assert_eq!(comma.progress(), Progress::NeedInput);
    }

    let value = parser.advance(b"null]", output, true).unwrap();
    assert_eq!(value.consumed(), 4);
    assert_eq!(value.progress(), Progress::Event(Event::Null));
    let end = parser.advance(b"]", output, true).unwrap();
    assert_eq!(end.consumed(), 1);
    assert_eq!(
        end.progress(),
        Progress::Event(Event::ContainerEnd(ContainerKind::Array))
    );
    let complete = parser.advance(&[], output, true).unwrap();
    assert_eq!(complete.progress(), Progress::Complete);
    assert_eq!(parser.position().offset(), members * 5 + 1);
}

fn run_residency_suite(scalar_bytes: u64, members: u64) {
    assert!(std::mem::size_of::<Parser<0>>() <= 128);
    assert!(std::mem::size_of::<Parser<1>>() <= 144);
    assert!(std::mem::size_of::<Parser<128>>() <= 512);
    assert_eq!(
        std::mem::size_of::<Parser<128>>(),
        std::mem::size_of_val(&Parser::<128>::new())
    );
    assert_eq!(REPEATED_A.len(), WINDOW_BYTES);
    assert_eq!(REPEATED_ZERO.len(), WINDOW_BYTES);
    assert_eq!(REPEATED_SPACE.len(), WINDOW_BYTES);

    let mut output = [0; WINDOW_BYTES];
    let guard = AllocationGuard::begin();
    parse_repeated_string(black_box(scalar_bytes), &mut output);
    parse_repeated_number(black_box(scalar_bytes), &mut output);
    parse_repeated_whitespace(black_box(scalar_bytes), &mut output);
    parse_broad_array(black_box(members), &mut output);
    let allocation_calls = guard.finish();

    assert_eq!(allocation_calls, 0, "parser execution allocated");
}

#[test]
fn fixed_residency_smoke_plateau() {
    run_residency_suite(SMOKE_SCALAR_BYTES, SMOKE_MEMBERS);
}

#[test]
#[ignore = "explicit multi-gigabyte release-mode residency gate"]
fn multi_gigabyte_fixed_residency_plateau() {
    run_residency_suite(STRESS_SCALAR_BYTES, STRESS_MEMBERS);
}
