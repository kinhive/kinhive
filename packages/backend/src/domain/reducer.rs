/// Result type for reducer operations: either `(new_state, effects)` or an error.
pub type ReducerResult<S, E, Err> = Result<(S, Vec<E>), Err>;

/// Pure state-machine reducer pattern for domain logic.
///
/// A `DomainReducer` maps `(State, Event) → (State, Vec<Effect>)` as a pure
/// function with no IO. Effects are descriptors executed after the reducer
/// returns — keeping the transition logic deterministic and testable.
pub trait DomainReducer {
    type State;
    type Event;
    type Effect;
    type Error: std::error::Error;

    /// Compute the next state and any side-effect descriptors from the current
    /// state and an incoming event.
    fn reduce(
        state: &Self::State,
        event: &Self::Event,
    ) -> ReducerResult<Self::State, Self::Effect, Self::Error>;
}

/// Process a batch of events through a reducer, accumulating effects.
///
/// Events are folded left-to-right. If any single reduction fails, the entire
/// batch is aborted and the error returned. On success, returns the final
/// state and all accumulated effects in order.
pub fn reduce_batch<R: DomainReducer>(
    initial_state: &R::State,
    events: &[R::Event],
) -> ReducerResult<R::State, R::Effect, R::Error>
where
    R::State: Clone,
{
    let mut state = initial_state.clone();
    let mut all_effects = Vec::new();

    for event in events {
        let (new_state, effects) = R::reduce(&state, event)?;
        state = new_state;
        all_effects.extend(effects);
    }

    Ok((state, all_effects))
}
