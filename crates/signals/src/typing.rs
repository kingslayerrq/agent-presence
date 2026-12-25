use std::collections::VecDeque;

use presence_core::Agent;

/// One or two keys are a shortcut, not typing.
const KEYS_TO_START: usize = 3;
const START_WITHIN_MS: u64 = 3_000;
/// People stop to think in the middle of a prompt.
const PAUSE_MS: u64 = 8_000;
/// The clocks being compared are not perfectly in step, so one moment can be
/// reported a little differently each time.
const SAME_MOMENT_MS: u64 = 60;

/// Tells typing from other input by when things happened, and nothing else.
#[derive(Default)]
pub struct Typing {
    agent: Option<Agent>,
    last_input: u64,
    keys: VecDeque<u64>,
    typing: bool,
}

impl Typing {
    /// `last_input` is when anything was last touched, `last_mouse` when the
    /// mouse last moved, clicked or scrolled. Returns the time of the last key
    /// while you are typing in `front`.
    pub fn update(
        &mut self,
        now: u64,
        front: Option<Agent>,
        last_input: u64,
        last_mouse: u64,
    ) -> Option<u64> {
        if front != self.agent {
            *self = Typing {
                agent: front,
                last_input,
                ..Typing::default()
            };
        }
        self.agent?;

        let is_new = last_input > self.last_input + SAME_MOMENT_MS;
        self.last_input = last_input;
        if is_new && last_input > last_mouse + SAME_MOMENT_MS {
            self.keys.push_back(last_input);
        }
        let limit = if self.typing {
            PAUSE_MS
        } else {
            START_WITHIN_MS
        };
        self.keys.retain(|key| now.saturating_sub(*key) < limit);
        self.typing = !self.keys.is_empty() && (self.typing || self.keys.len() >= KEYS_TO_START);
        self.keys.back().copied().filter(|_| self.typing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE: Option<Agent> = Some(Agent::Claude);

    /// Feeds one sample every half second and returns what each one said.
    fn play(typing: &mut Typing, from: u64, samples: &[(Option<Agent>, &str)]) -> Vec<bool> {
        let (mut input, mut mouse) = (0, 0);
        let mut heard = Vec::new();
        for (i, (front, what)) in samples.iter().enumerate() {
            let now = from + i as u64 * 500;
            match *what {
                "key" => input = now - 100,
                "mouse" => (input, mouse) = (now - 100, now - 100),
                _ => {}
            }
            heard.push(typing.update(now, *front, input, mouse).is_some());
        }
        heard
    }

    #[test]
    fn several_keys_are_typing_and_a_shortcut_is_not() {
        let key = (CLAUDE, "key");
        let none = (CLAUDE, "");
        let heard = play(&mut Typing::default(), 10_000, &[key, key, none, none]);
        assert_eq!(heard, [false; 4]);
        let heard = play(&mut Typing::default(), 10_000, &[none, key, key, none, key]);
        assert_eq!(heard, [false, false, false, false, true]);
    }

    #[test]
    fn scrolling_and_moving_the_mouse_are_not_typing() {
        let heard = play(&mut Typing::default(), 10_000, &[(CLAUDE, "mouse"); 30]);
        assert!(!heard.contains(&true));
    }

    #[test]
    fn one_key_reported_twice_is_still_one_key() {
        let mut typing = Typing::default();
        typing.update(10_000, CLAUDE, 0, 0);
        for (now, wobble) in [(10_500, 0), (11_000, 16), (11_500, 3), (12_000, 16)] {
            assert_eq!(typing.update(now, CLAUDE, 10_400 + wobble, 0), None);
        }
    }

    #[test]
    fn typing_lasts_through_a_short_pause() {
        let mut samples = vec![(CLAUDE, "key"); 6];
        samples.extend([(CLAUDE, ""); 20]);
        let heard = play(&mut Typing::default(), 10_000, &samples);
        assert!(heard[5..20].iter().all(|t| *t));
        assert!(!heard[24]);
    }

    #[test]
    fn typing_elsewhere_does_not_count() {
        let mut samples = vec![(None, "key"); 10];
        samples.extend([(CLAUDE, ""); 2]);
        let heard = play(&mut Typing::default(), 10_000, &samples);
        assert!(!heard.contains(&true));

        let mut samples = vec![(CLAUDE, "key"); 6];
        samples.extend([(Some(Agent::Cursor), ""); 1]);
        let heard = play(&mut Typing::default(), 10_000, &samples);
        assert_eq!(heard[5..], [true, false]);
    }
}
