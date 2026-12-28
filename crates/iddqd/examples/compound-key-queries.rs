//! An example demonstrating queries over a compound key with
//! `IdOrdMap::range_by` and `chunk_by`.

use iddqd::{IdOrdItem, IdOrdMap, id_ord_map::Range, id_upcast};
use std::{cmp::Ordering, iter, ops};

#[derive(Debug)]
struct Event {
    user_id: u64,
    timestamp: u64,
    message: String,
}

// Events are sorted by user, then by timestamp within each user. All the
// queries below rely on this order.
impl IdOrdItem for Event {
    type Key<'a> = (u64, u64);

    fn key(&self) -> Self::Key<'_> {
        (self.user_id, self.timestamp)
    }

    id_upcast!();
}

/// Returns all of a user's events, oldest first.
fn user_events(events: &IdOrdMap<Event>, user_id: u64) -> Range<'_, Event> {
    events.range_by(|key| key.0.cmp(&user_id))
}

/// Returns a user's events with timestamps in the given range, oldest first.
fn user_events_between(
    events: &IdOrdMap<Event>,
    user_id: u64,
    timestamps: ops::Range<u64>,
) -> Range<'_, Event> {
    events.range_by(|key| {
        key.0.cmp(&user_id).then_with(|| {
            if key.1 < timestamps.start {
                Ordering::Less
            } else if key.1 < timestamps.end {
                Ordering::Equal
            } else {
                Ordering::Greater
            }
        })
    })
}

/// Returns a user's most recent event at or before the given timestamp.
fn latest_user_event_at(
    events: &IdOrdMap<Event>,
    user_id: u64,
    timestamp: u64,
) -> Option<&Event> {
    // The range is double-ended, so next_back efficiently finds the last event.
    events
        .range_by(|key| {
            key.0.cmp(&user_id).then_with(|| {
                if key.1 <= timestamp {
                    Ordering::Equal
                } else {
                    Ordering::Greater
                }
            })
        })
        .next_back()
}

/// Returns the oldest event for each user, ordered by user ID.
fn first_event_per_user(
    events: &IdOrdMap<Event>,
) -> impl Iterator<Item = &Event> {
    // Each step searches for the first event with a greater user ID, so the
    // rest of the current user's events are efficiently skipped. This is
    // O(users × log(events)).
    //
    // In databases, this is called a loose indexscan:
    // https://wiki.postgresql.org/wiki/Loose_indexscan
    iter::successors(events.first(), |prev| {
        events
            .range_by(|key| {
                if key.0 <= prev.user_id {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            })
            .next()
    })
}

/// Returns all users' events with timestamps in the given range, ordered by
/// user ID and then by timestamp.
fn events_between(
    events: &IdOrdMap<Event>,
    timestamps: ops::Range<u64>,
) -> impl Iterator<Item = &Event> {
    // The timestamp isn't a prefix of the key, so a single range_by call isn't
    // sufficient to select these events with IdOrdMap. Instead, we find each
    // user in turn via `first_event_per_user`, and then search for the
    // timestamps within that user's events via `user_events_between`.
    //
    // In databases, this is called an index skip scan. It is faster than
    // filtering all the events if there are few users and many events per user.
    first_event_per_user(events).flat_map(move |first| {
        user_events_between(events, first.user_id, timestamps.clone())
    })
}

/// Splits each user's events into sessions.
///
/// A new session starts when more than `max_gap` has passed since the user's
/// previous event.
fn sessions(
    events: &IdOrdMap<Event>,
    max_gap: u64,
) -> impl Iterator<Item = Range<'_, Event>> {
    // Where a session ends depends on the gap between two neighboring events,
    // so we use chunk_by, which compares pairs of events.
    //
    // The subtraction can't underflow, because per our key order, events for
    // the same user are sorted by timestamp.
    //
    // In databases, this is called a gaps and islands query.
    events.chunk_by(move |a, b| {
        a.user_id == b.user_id && b.timestamp - a.timestamp <= max_gap
    })
}

fn main() {
    let mut events = IdOrdMap::new();
    for (user_id, timestamp, message) in [
        (7, 150, "login"),
        (3, 100, "login"),
        (3, 300, "logout"),
        (12, 50, "signup"),
        (3, 200, "upload"),
        (7, 250, "download"),
        (7, 500, "login"),
    ] {
        events
            .insert_unique(Event {
                user_id,
                timestamp,
                message: message.to_owned(),
            })
            .expect("each (user_id, timestamp) pair is unique");
    }

    println!("all events for user 3:");
    for event in user_events(&events, 3) {
        println!("  {event:?}");
    }
    assert_eq!(
        messages(user_events(&events, 3)),
        ["login", "upload", "logout"]
    );

    // The end of the range is exclusive, so the event at 300 isn't included.
    println!("events for user 3 in 150..300:");
    for event in user_events_between(&events, 3, 150..300) {
        println!("  {event:?}");
    }
    assert_eq!(messages(user_events_between(&events, 3, 150..300)), ["upload"]);

    let latest = latest_user_event_at(&events, 7, 200);
    println!("latest event for user 7 at 200: {latest:?}");
    assert_eq!(latest.map(IdOrdItem::key), Some((7, 150)));

    // User 7 doesn't have any events at or below timestamp 100.
    assert!(latest_user_event_at(&events, 7, 100).is_none());

    println!("first event for each user:");
    for event in first_event_per_user(&events) {
        println!("  {event:?}");
    }
    let first_keys: Vec<_> =
        first_event_per_user(&events).map(IdOrdItem::key).collect();
    assert_eq!(first_keys, [(3, 100), (7, 150), (12, 50)]);

    println!("events for all users in 150..300:");
    for event in events_between(&events, 150..300) {
        println!("  {event:?}");
    }
    let keys_between: Vec<_> =
        events_between(&events, 150..300).map(IdOrdItem::key).collect();
    assert_eq!(keys_between, [(3, 200), (7, 150), (7, 250)]);

    // User 7's login at 500 is 250 timestamp units after their previous event,
    // so it starts a new session.
    println!("sessions with a maximum gap of 100:");
    for session in sessions(&events, 100) {
        println!("  {:?}", session.map(IdOrdItem::key).collect::<Vec<_>>());
    }
    let session_keys: Vec<Vec<_>> = sessions(&events, 100)
        .map(|session| session.map(IdOrdItem::key).collect())
        .collect();
    assert_eq!(
        session_keys,
        [
            vec![(3, 100), (3, 200), (3, 300)],
            vec![(7, 150), (7, 250)],
            vec![(7, 500)],
            vec![(12, 50)],
        ]
    );
}

fn messages(events: Range<'_, Event>) -> Vec<&str> {
    events.map(|event| event.message.as_str()).collect()
}
