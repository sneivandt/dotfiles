//! Lightweight test mock infrastructure for [`Executor`] and small internal traits.
//!
//! Replaces `mockall` for the two mocked traits in this crate so unit-test builds
//! avoid compiling `mockall_derive`, `syn 2`, and `predicates`.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;

use super::{CommandSpec, ExecError, ExecResult, Executor};

/// Ordering constraint shared across mock expectations.
///
/// Expectations registered with [`Expectation::in_sequence`] or
/// [`StrExpectation::in_sequence`] become eligible only after all earlier steps
/// added to the same sequence have satisfied their expected call counts.
#[derive(Debug, Default)]
pub(crate) struct Sequence {
    steps: Vec<Arc<AtomicBool>>,
}

impl Sequence {
    /// Create a new empty call sequence.
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn register(&mut self, satisfied: Arc<AtomicBool>) -> SequenceSlot {
        let predecessors = self.steps.clone();
        self.steps.push(satisfied);
        SequenceSlot { predecessors }
    }
}

#[derive(Debug)]
struct SequenceSlot {
    predecessors: Vec<Arc<AtomicBool>>,
}

impl SequenceSlot {
    fn is_ready(&self) -> bool {
        self.predecessors
            .iter()
            .all(|flag| flag.load(Ordering::Acquire))
    }
}

type ArgMatcher<T> = Box<dyn Fn(&T) -> bool + Send>;
type OwnedReturning<Arg, Ret> = Box<dyn FnMut(Arg) -> Ret + Send>;
type OwnedReturnOnce<Arg, Ret> = Box<dyn FnOnce(Arg) -> Ret + Send>;
type StrReturning<Ret> = Box<dyn FnMut(&str) -> Ret + Send>;
type StrReturnOnce<Ret> = Box<dyn FnOnce(&str) -> Ret + Send>;

/// Equality matcher for mock expectation arguments.
#[derive(Debug)]
pub(crate) struct Eq<V>(V);

/// Match an argument equal to `value`.
#[must_use]
pub(crate) const fn eq<V>(value: V) -> Eq<V> {
    Eq(value)
}

/// Convert a matcher into a boxed argument predicate.
pub(crate) trait IntoMatcher<T: ?Sized> {
    /// Convert this matcher into a predicate closure.
    fn into_matcher(self) -> ArgMatcher<T>;
}

impl IntoMatcher<str> for Eq<&str> {
    fn into_matcher(self) -> ArgMatcher<str> {
        let expected = self.0.to_owned();
        Box::new(move |actual: &str| actual == expected)
    }
}

impl IntoMatcher<str> for Eq<String> {
    fn into_matcher(self) -> ArgMatcher<str> {
        let expected = self.0;
        Box::new(move |actual: &str| actual == expected)
    }
}

impl<T: PartialEq + Send + 'static> IntoMatcher<T> for Eq<T> {
    fn into_matcher(self) -> ArgMatcher<T> {
        let expected = self.0;
        Box::new(move |actual: &T| *actual == expected)
    }
}

enum OwnedAction<Arg, Ret> {
    None,
    Returning(OwnedReturning<Arg, Ret>),
    ReturnOnce(Option<OwnedReturnOnce<Arg, Ret>>),
}

enum StrAction<Ret> {
    None,
    Returning(StrReturning<Ret>),
    ReturnOnce(Option<StrReturnOnce<Ret>>),
}

struct ExpectationCore {
    expected_calls: Option<usize>,
    calls: usize,
    sequences: Vec<SequenceSlot>,
    seq_satisfied: Arc<AtomicBool>,
}

impl ExpectationCore {
    fn new() -> Self {
        Self {
            expected_calls: None,
            calls: 0,
            sequences: Vec::new(),
            seq_satisfied: Arc::new(AtomicBool::new(false)),
        }
    }

    fn set_times(&mut self, count: usize) {
        self.expected_calls = Some(count);
        self.seq_satisfied
            .store(self.calls >= count, Ordering::Release);
    }

    fn in_sequence(&mut self, sequence: &mut Sequence) {
        let slot = sequence.register(Arc::clone(&self.seq_satisfied));
        self.sequences.push(slot);
    }

    const fn has_remaining(&self) -> bool {
        match self.expected_calls {
            Some(max) => self.calls < max,
            None => true,
        }
    }

    fn is_sequence_ready(&self) -> bool {
        self.sequences.iter().all(SequenceSlot::is_ready)
    }

    fn record_call(&mut self) {
        self.calls += 1;
        let threshold = self.expected_calls.unwrap_or(1);
        if self.calls >= threshold {
            self.seq_satisfied.store(true, Ordering::Release);
        }
    }

    fn verify(&self, method: &str, index: usize) {
        if let Some(expected) = self.expected_calls {
            assert_eq!(
                self.calls, expected,
                "mock expectation #{index} for {method} called {} time(s), expected {expected}",
                self.calls
            );
        }
    }
}

/// Expectation for a mocked method taking an owned argument `Arg`.
pub(crate) struct Expectation<Arg, Ret> {
    core: ExpectationCore,
    matcher: Option<ArgMatcher<Arg>>,
    action: OwnedAction<Arg, Ret>,
}

impl<Arg, Ret> Expectation<Arg, Ret> {
    fn new() -> Self {
        Self {
            core: ExpectationCore::new(),
            matcher: None,
            action: OwnedAction::None,
        }
    }

    /// Require an exact number of calls.
    pub(crate) fn times(&mut self, count: usize) -> &mut Self {
        self.core.set_times(count);
        self
    }

    /// Require exactly one call.
    pub(crate) fn once(&mut self) -> &mut Self {
        self.times(1)
    }

    /// Require zero calls.
    pub(crate) fn never(&mut self) -> &mut Self {
        self.times(0)
    }

    /// Constrain the argument with a matcher such as [`eq`].
    pub(crate) fn with<M: IntoMatcher<Arg>>(&mut self, matcher: M) -> &mut Self {
        self.matcher = Some(matcher.into_matcher());
        self
    }

    /// Constrain the argument with a predicate closure.
    pub(crate) fn withf<F>(&mut self, predicate: F) -> &mut Self
    where
        F: Fn(&Arg) -> bool + Send + 'static,
    {
        self.matcher = Some(Box::new(predicate));
        self
    }

    /// Bind this expectation to `sequence`.
    pub(crate) fn in_sequence(&mut self, sequence: &mut Sequence) -> &mut Self {
        self.core.in_sequence(sequence);
        self
    }

    /// Compute the return value on each matching call.
    pub(crate) fn returning<F>(&mut self, func: F) -> &mut Self
    where
        F: FnMut(Arg) -> Ret + Send + 'static,
    {
        self.action = OwnedAction::Returning(Box::new(func));
        self
    }

    /// Compute the return value once on a matching call.
    pub(crate) fn return_once<F>(&mut self, func: F) -> &mut Self
    where
        F: FnOnce(Arg) -> Ret + Send + 'static,
    {
        self.action = OwnedAction::ReturnOnce(Some(Box::new(func)));
        self
    }

    fn matches(&self, arg: &Arg) -> bool {
        self.matcher.as_ref().is_none_or(|predicate| predicate(arg))
    }
}

/// Expectation for a mocked method taking `&str`.
pub(crate) struct StrExpectation<Ret> {
    core: ExpectationCore,
    matcher: Option<ArgMatcher<str>>,
    action: StrAction<Ret>,
}

impl<Ret> StrExpectation<Ret> {
    fn new() -> Self {
        Self {
            core: ExpectationCore::new(),
            matcher: None,
            action: StrAction::None,
        }
    }

    /// Require an exact number of calls.
    pub(crate) fn times(&mut self, count: usize) -> &mut Self {
        self.core.set_times(count);
        self
    }

    /// Require exactly one call.
    pub(crate) fn once(&mut self) -> &mut Self {
        self.times(1)
    }

    /// Constrain the `&str` argument with a matcher such as [`eq`].
    pub(crate) fn with<M: IntoMatcher<str>>(&mut self, matcher: M) -> &mut Self {
        self.matcher = Some(matcher.into_matcher());
        self
    }

    /// Constrain the `&str` argument with a predicate closure.
    pub(crate) fn withf<F>(&mut self, predicate: F) -> &mut Self
    where
        F: Fn(&str) -> bool + Send + 'static,
    {
        self.matcher = Some(Box::new(predicate));
        self
    }

    /// Bind this expectation to `sequence`.
    pub(crate) fn in_sequence(&mut self, sequence: &mut Sequence) -> &mut Self {
        self.core.in_sequence(sequence);
        self
    }

    /// Compute the return value on each matching call.
    pub(crate) fn returning<F>(&mut self, func: F) -> &mut Self
    where
        F: FnMut(&str) -> Ret + Send + 'static,
    {
        self.action = StrAction::Returning(Box::new(func));
        self
    }

    /// Compute the return value once on a matching call.
    pub(crate) fn return_once<F>(&mut self, func: F) -> &mut Self
    where
        F: FnOnce(&str) -> Ret + Send + 'static,
    {
        self.action = StrAction::ReturnOnce(Some(Box::new(func)));
        self
    }

    /// Return a cloned constant value on each matching call.
    pub(crate) fn return_const(&mut self, value: Ret) -> &mut Self
    where
        Ret: Clone + Send + 'static,
    {
        self.returning(move |_| value.clone())
    }

    fn matches(&self, arg: &str) -> bool {
        self.matcher.as_ref().is_none_or(|predicate| predicate(arg))
    }
}

/// Collection of expectations for one owned-argument method.
pub(crate) struct OwnedMethod<Arg, Ret> {
    name: &'static str,
    expectations: Mutex<Vec<Expectation<Arg, Ret>>>,
}

impl<Arg, Ret> OwnedMethod<Arg, Ret> {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            name,
            expectations: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn expect(&mut self) -> &mut Expectation<Arg, Ret> {
        let expectations = self.expectations.get_mut().unwrap();
        expectations.push(Expectation::new());
        expectations.last_mut().unwrap()
    }

    pub(crate) fn call(&self, arg: Arg) -> Ret
    where
        Arg: fmt::Debug,
    {
        let mut expectations = self.expectations.lock().unwrap();
        for expectation in expectations.iter_mut() {
            if !expectation.matches(&arg) {
                continue;
            }
            assert!(
                expectation.core.expected_calls != Some(0),
                "unexpected call to {}({arg:?}): expected 0 times",
                self.name
            );
            if !expectation.core.has_remaining() || !expectation.core.is_sequence_ready() {
                continue;
            }
            expectation.core.record_call();
            return match &mut expectation.action {
                OwnedAction::Returning(func) => func(arg),
                OwnedAction::ReturnOnce(slot) => {
                    let func = slot.take().unwrap_or_else(|| {
                        panic!("return_once action already consumed for {}", self.name)
                    });
                    drop(expectations);
                    func(arg)
                }
                OwnedAction::None => {
                    panic!("no return action configured for {}({arg:?})", self.name)
                }
            };
        }
        panic!(
            "no matching mock expectation for {}({arg:?}) ({} registered)",
            self.name,
            expectations.len()
        );
    }
}

impl<Arg, Ret> Drop for OwnedMethod<Arg, Ret> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let expectations = self.expectations.get_mut().unwrap();
        for (index, expectation) in expectations.iter().enumerate() {
            expectation.core.verify(self.name, index);
        }
    }
}

/// Collection of expectations for one `&str`-argument method.
pub(crate) struct StrMethod<Ret> {
    name: &'static str,
    expectations: Mutex<Vec<StrExpectation<Ret>>>,
}

impl<Ret> StrMethod<Ret> {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            name,
            expectations: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn expect(&mut self) -> &mut StrExpectation<Ret> {
        let expectations = self.expectations.get_mut().unwrap();
        expectations.push(StrExpectation::new());
        expectations.last_mut().unwrap()
    }

    pub(crate) fn call(&self, arg: &str) -> Ret {
        let mut expectations = self.expectations.lock().unwrap();
        for expectation in expectations.iter_mut() {
            if !expectation.matches(arg) {
                continue;
            }
            assert!(
                expectation.core.expected_calls != Some(0),
                "unexpected call to {}({arg:?}): expected 0 times",
                self.name
            );
            if !expectation.core.has_remaining() || !expectation.core.is_sequence_ready() {
                continue;
            }
            expectation.core.record_call();
            return match &mut expectation.action {
                StrAction::Returning(func) => func(arg),
                StrAction::ReturnOnce(slot) => {
                    let func = slot.take().unwrap_or_else(|| {
                        panic!("return_once action already consumed for {}", self.name)
                    });
                    drop(expectations);
                    func(arg)
                }
                StrAction::None => {
                    panic!("no return action configured for {}({arg:?})", self.name)
                }
            };
        }
        panic!(
            "no matching mock expectation for {}({arg:?}) ({} registered)",
            self.name,
            expectations.len()
        );
    }
}

impl<Ret> Drop for StrMethod<Ret> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let expectations = self.expectations.get_mut().unwrap();
        for (index, expectation) in expectations.iter().enumerate() {
            expectation.core.verify(self.name, index);
        }
    }
}

/// Configurable test double for [`Executor`].
pub(crate) struct MockExecutor {
    execute: OwnedMethod<CommandSpec, std::result::Result<ExecResult, ExecError>>,
    which: StrMethod<bool>,
    which_path: StrMethod<Result<PathBuf>>,
}

impl fmt::Debug for MockExecutor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockExecutor").finish_non_exhaustive()
    }
}

impl Default for MockExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl MockExecutor {
    /// Create an empty mock executor with no expectations.
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            execute: OwnedMethod::new("Executor::execute"),
            which: StrMethod::new("Executor::which"),
            which_path: StrMethod::new("Executor::which_path"),
        }
    }

    /// Register an expectation for [`Executor::execute`].
    pub(crate) fn expect_execute(
        &mut self,
    ) -> &mut Expectation<CommandSpec, std::result::Result<ExecResult, ExecError>> {
        self.execute.expect()
    }

    /// Register an expectation for [`Executor::which`].
    pub(crate) fn expect_which(&mut self) -> &mut StrExpectation<bool> {
        self.which.expect()
    }

    /// Register an expectation for [`Executor::which_path`].
    pub(crate) fn expect_which_path(&mut self) -> &mut StrExpectation<Result<PathBuf>> {
        self.which_path.expect()
    }
}

impl Executor for MockExecutor {
    fn execute(&self, spec: CommandSpec) -> std::result::Result<ExecResult, ExecError> {
        self.execute.call(spec)
    }

    fn which(&self, program: &str) -> bool {
        self.which.call(program)
    }

    fn which_path(&self, program: &str) -> Result<PathBuf> {
        self.which_path.call(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_enforces_cross_method_ordering_and_saturation() {
        let mut seq = Sequence::new();
        let mut mock = MockExecutor::new();
        mock.expect_which()
            .with(eq("tool"))
            .once()
            .in_sequence(&mut seq)
            .return_const(true);
        mock.expect_execute()
            .with(eq(CommandSpec::new("tool")))
            .once()
            .in_sequence(&mut seq)
            .return_once(|_| Ok(ExecResult::success("ok")));

        assert!(mock.which("tool"));
        assert_eq!(mock.execute(CommandSpec::new("tool")).unwrap().stdout, "ok");
    }

    #[test]
    #[should_panic(expected = "no matching mock expectation")]
    fn sequence_rejects_out_of_order_calls() {
        let mut seq = Sequence::new();
        let mut mock = MockExecutor::new();
        mock.expect_which()
            .with(eq("first"))
            .once()
            .in_sequence(&mut seq)
            .return_const(true);
        mock.expect_which()
            .with(eq("second"))
            .once()
            .in_sequence(&mut seq)
            .return_const(true);

        let _ = mock.which("second");
    }

    #[test]
    #[should_panic(expected = "expected 0 times")]
    fn never_expectation_panics_before_fallback() {
        let mut mock = MockExecutor::new();
        mock.expect_execute()
            .withf(|spec| spec.program() == "forbidden")
            .never();
        mock.expect_execute()
            .returning(|_| Ok(ExecResult::success("")));

        drop(mock.execute(CommandSpec::new("forbidden")));
    }

    #[test]
    #[should_panic(expected = "called 0 time(s), expected 1")]
    fn drop_verifies_unsatisfied_expectations() {
        let mut mock = MockExecutor::new();
        mock.expect_which().once().return_const(true);
    }
}
