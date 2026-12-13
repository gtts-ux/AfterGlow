//! This clock caps presentation. The bus separately follows elapsed time.
use super::*;

#[derive(Default)]
pub(crate) struct Pacer {
    next: Option<Instant>,
    limit: u16,
}

impl Pacer {
    pub fn begin(&mut self, limit: u16) {
        let now = Instant::now();
        let period = Duration::from_secs_f64(1.0 / f64::from(limit));
        let target = if self.limit == limit {
            self.next.unwrap_or(now)
        } else {
            now
        };
        self.limit = limit;
        // The event loop can wake early for input or an animation. Sleep any
        // remaining fraction of a frame instead of spinning or uploading twice.
        if target > now {
            std::thread::sleep(target - now)
        }
        self.next = Some(next_deadline(target, Instant::now(), period));
    }

    pub fn schedule(&self, ctx: &Context) {
        if let Some(deadline) = self.next {
            let remaining = deadline.saturating_duration_since(Instant::now());
            // At high refresh rates, a timer and a second event loop wakeup can
            // consume most of a frame. begin() still enforces the deadline.
            if remaining <= Duration::from_millis(5) {
                ctx.request_repaint();
                return;
            }
            // egui 0.31 subtracts predicted_dt when scheduling the wake-up.
            let predicted = ctx.input(|i| Duration::from_secs_f32(i.predicted_dt));
            ctx.request_repaint_after(
                predicted + remaining.saturating_sub(Duration::from_millis(2)),
            );
        } else {
            ctx.request_repaint();
        }
    }

    pub fn idle(&mut self) {
        self.next = None
    }
}

fn next_deadline(target: Instant, now: Instant, period: Duration) -> Instant {
    // Preserve fractional cadence after small scheduler delays. A missed
    // period or long stall starts a fresh schedule, never a catch-up burst.
    if now.saturating_duration_since(target) >= period {
        now + period
    } else {
        target + period
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presentation_clock_does_not_accumulate_wakeup_latency_or_replay_stalls() {
        for rate in [30u16, 60, 90, 120, 144, 165, 240] {
            let period = Duration::from_secs_f64(1. / f64::from(rate));
            let start = Instant::now();
            let mut deadline = start;
            for _ in 0..rate {
                deadline = next_deadline(deadline, deadline + Duration::from_micros(500), period);
            }
            assert!((deadline.duration_since(start).as_secs_f64() - 1.).abs() < 0.000001);
            let late = deadline + Duration::from_secs(2);
            assert_eq!(next_deadline(deadline, late, period), late + period);
        }
    }
}
