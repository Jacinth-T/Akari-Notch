import { useEffect, useState } from "react";
import { AnimatePresence, motion, useIsPresent } from "motion/react";
import { content } from "../design/motion";
import { formatTimeParts } from "../lib/format";
import { settings } from "../settings/store";
import { privacy } from "../features/privacy/store";
import { discordState } from "../features/discord/store";

interface NotchClockProps {
  visible: boolean;
}

/**
 * Clock in the middle of the closed normal notch.
 * Updates once per minute on the minute boundary, with zero idle work when hidden.
 */
export function NotchClock({ visible }: NotchClockProps) {
  const now = useMinuteClock(visible);
  const { units, privacyDots } = settings.use();
  const p = privacy.use();
  const call = discordState.use().call;
  const talk = p.mic || p.camera || (!!call && !call.mute);
  const hasDots = privacyDots && !!(p.screen || talk);
  const { time, period } = formatTimeParts(now, units.clock);

  return (
    <AnimatePresence>
      {visible && (
        <motion.div
          key="notch-clock"
          className="pointer-events-none absolute inset-0 flex items-center justify-center"
          initial={{ opacity: 0, filter: "blur(4px)" }}
          animate={{ opacity: 1, filter: "blur(0px)", transition: content.enter }}
          exit={{ opacity: 0, filter: "blur(4px)", transition: content.exit }}
        >
          <div
            className="flex items-baseline transition-transform duration-200"
            style={{ transform: hasDots ? "translateX(-6px)" : undefined }}
          >
            <ClockReadout time={time} period={period} />
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

/** Compact clock readout for the right edge of the closed notch while music plays. */
export function NotchClockTime() {
  const isPresent = useIsPresent();
  const now = useMinuteClock(isPresent);
  const clockFormat = settings.use().units.clock;
  const { time, period } = formatTimeParts(now, clockFormat);

  return (
    <div className="flex shrink-0 items-baseline">
      <ClockReadout time={time} period={period} />
    </div>
  );
}

function ClockReadout({ time, period }: { time: string; period: string }) {
  const techno = settings.use().design === "techno";
  return (
    <>
      <span
        className={`font-clock text-label select-none${techno ? "" : " tabular"}`}
        style={{
          fontSize: "var(--clock-time-size)",
          lineHeight: "var(--clock-time-leading)",
          fontWeight: "var(--clock-weight)",
        }}
      >
        {techno
          ? Array.from(time, (ch, i) =>
              /\d/.test(ch) ? (
                <span key={i} className="inline-block w-[0.78em] text-center">
                  {ch}
                </span>
              ) : (
                ch
              ),
            )
          : time}
      </span>
      {period && (
        <span
          className="font-clock ml-1 text-white/70 select-none"
          style={{
            fontSize: "var(--clock-period-size)",
            fontWeight: "var(--clock-weight)",
          }}
        >
          {period}
        </span>
      )}
    </>
  );
}

/**
 * Timer aligned to the wall-clock minute boundary.
 * Completely pauses and cleans up timeouts when `enabled` is false.
 */
function useMinuteClock(enabled: boolean): Date {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    if (!enabled) return;

    setNow(new Date());

    let timerId: number | undefined;

    const scheduleNext = () => {
      const msUntilNextMinute = Math.max(100, 60_000 - (Date.now() % 60_000) + 20);
      timerId = window.setTimeout(() => {
        setNow(new Date());
        scheduleNext();
      }, msUntilNextMinute);
    };

    scheduleNext();

    const onVisibility = () => {
      if (document.visibilityState === "visible") {
        setNow(new Date());
        scheduleNext();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);

    return () => {
      if (timerId !== undefined) {
        window.clearTimeout(timerId);
      }
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [enabled]);

  return now;
}
