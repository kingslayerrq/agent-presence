use presence_core::{Agent, Voice};

/// A chime when the microphone opens is not the agent speaking.
const NOISE_TO_TALK: u32 = 3;
/// Neither side says something all the time.
const SILENCE_TO_END: u32 = 6;

/// Tells dictating from talking. Counts are in samples.
#[derive(Default)]
pub struct Speech {
    voice: Option<Voice>,
    noise: u32,
    silence: u32,
}

impl Speech {
    /// `microphone` is the agent that has it open. `noise` says whether an
    /// agent's app is making any sound.
    pub fn update(
        &mut self,
        microphone: Option<Agent>,
        noise: impl FnOnce(Agent) -> bool,
    ) -> Option<Voice> {
        let agent = microphone.or(self.voice.as_ref().map(|v| v.agent))?;
        if self.voice.as_ref().is_some_and(|v| v.agent != agent) {
            *self = Speech::default();
        }
        let noise = noise(agent);
        self.noise += u32::from(noise);
        self.silence = match microphone.is_some() || noise {
            true => 0,
            false => self.silence + 1,
        };
        let conversation = self.noise >= NOISE_TO_TALK;
        // Some apps close the microphone while the agent speaks.
        let goes_on = conversation && self.silence < SILENCE_TO_END;
        if microphone.is_none() && !goes_on {
            *self = Speech::default();
            return None;
        }
        self.voice = Some(Voice {
            agent,
            conversation,
        });
        self.voice.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `m` microphone, `n` noise, `b` both, `.` neither. Answers with `d` for
    /// dictating, `t` for talking and `.` for nothing.
    fn play(samples: &str) -> String {
        let mut speech = Speech::default();
        let hear = |sample| {
            let microphone = matches!(sample, 'm' | 'b').then_some(Agent::Claude);
            match speech.update(microphone, |_| matches!(sample, 'n' | 'b')) {
                None => '.',
                Some(voice) if voice.conversation => 't',
                Some(_) => 'd',
            }
        };
        samples.chars().map(hear).collect()
    }

    #[test]
    fn a_silent_agent_is_being_dictated_to() {
        assert_eq!(play("..mmmm.."), "..dddd..");
        assert_eq!(play(".bmmmb.."), ".ddddd..", "a chime at each end");
    }

    #[test]
    fn an_agent_that_speaks_back_is_being_talked_to() {
        assert_eq!(play("mmbbbmmmmm"), "ddddtttttt");
        assert_eq!(play("bbbnnnnmm"), "ddttttttt", "it closes the microphone");
        assert_eq!(play("bbb.......m"), "ddtttttt..d", "and then it is over");
    }

    #[test]
    fn noise_without_a_microphone_is_nothing() {
        assert_eq!(play("nnnnnn"), "......");
    }
}
