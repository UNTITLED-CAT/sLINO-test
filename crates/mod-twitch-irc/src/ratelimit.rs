//! Лимиты Twitch как в Leafyrino (TwitchIrcServer.cpp:981, TwitchReadConnectionPool.cpp:25).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const MESSAGE_WINDOW: Duration = Duration::from_secs(32);
pub const MAX_MESSAGE_LEN: usize = 500;

/// Лимит отправки сообщений.
#[derive(Debug, Default)]
pub struct SendLimiter {
    pleb: VecDeque<Instant>,
    privileged: VecDeque<Instant>,
}

impl SendLimiter {
    /// Ok — можно отправлять (время записано). Err — причина отказа.
    pub fn check(&mut self, privileged: bool, now: Instant) -> Result<(), String> {
        let (q, max, gap) = if privileged {
            (&mut self.privileged, 99, Duration::from_millis(100))
        } else {
            (&mut self.pleb, 19, Duration::from_millis(1100))
        };
        if let Some(last) = q.back() {
            if *last + gap > now {
                return Err("слишком быстро: подождите немного".into());
            }
        }
        while q.front().is_some_and(|t| *t + MESSAGE_WINDOW < now) {
            q.pop_front();
        }
        if q.len() >= max {
            return Err(format!("лимит: не больше {max} сообщений за 30 секунд"));
        }
        q.push_back(now);
        Ok(())
    }
}

/// Корзина JOIN: `budget` входов за `cooldown`.
#[derive(Debug)]
pub struct JoinBucket {
    budget: usize,
    cooldown: Duration,
    used: VecDeque<Instant>,
}

impl JoinBucket {
    pub fn twitch() -> Self {
        Self { budget: 18, cooldown: Duration::from_millis(12_500), used: VecDeque::new() }
    }

    /// Сколько ждать до следующего JOIN (ноль — можно сразу; время записано).
    pub fn take(&mut self, now: Instant) -> Duration {
        while self.used.front().is_some_and(|t| *t + self.cooldown <= now) {
            self.used.pop_front();
        }
        if self.used.len() < self.budget {
            self.used.push_back(now);
            Duration::ZERO
        } else {
            (*self.used.front().unwrap() + self.cooldown) - now
        }
    }
}

/// Экспоненциальная задержка переподключения: 1, 2, 4, 8, 16, 32 с.
#[derive(Debug, Default)]
pub struct Backoff {
    step: u32,
}

impl Backoff {
    pub fn next(&mut self) -> Duration {
        let d = Duration::from_millis(1000 << self.step.min(5));
        self.step = (self.step + 1).min(5);
        d
    }
    pub fn reset(&mut self) {
        self.step = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_limits() {
        let mut l = SendLimiter::default();
        let t0 = Instant::now();
        assert!(l.check(false, t0).is_ok());
        assert!(l.check(false, t0 + Duration::from_millis(500)).is_err());
        let mut t = t0;
        for _ in 0..18 {
            t += Duration::from_millis(1200);
            assert!(l.check(false, t).is_ok());
        }
        t += Duration::from_millis(1200);
        assert!(l.check(false, t).unwrap_err().contains("19"));
        assert!(l.check(true, t).is_ok());
    }

    #[test]
    fn join_bucket() {
        let mut b = JoinBucket::twitch();
        let t = Instant::now();
        for _ in 0..18 {
            assert_eq!(b.take(t), Duration::ZERO);
        }
        assert_eq!(b.take(t), Duration::from_millis(12_500));
        assert_eq!(b.take(t + Duration::from_millis(12_500)), Duration::ZERO);
    }

    #[test]
    fn backoff() {
        let mut b = Backoff::default();
        let v: Vec<u64> = (0..7).map(|_| b.next().as_secs()).collect();
        assert_eq!(v, vec![1, 2, 4, 8, 16, 32, 32]);
    }
}
