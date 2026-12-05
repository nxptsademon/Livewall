import { useEffect, useMemo, useRef } from "react";

/**
 * Returns a function that calls `callback` at most once per `interval`
 * milliseconds, always delivering the latest arguments last.
 */
export function useThrottled<A extends unknown[]>(callback: (...args: A) => void, interval: number) {
  const latest = useRef(callback);
  latest.current = callback;
  const state = useRef<{ last: number; timer?: number; args?: A }>({ last: 0 });

  useEffect(() => () => window.clearTimeout(state.current.timer), []);

  return useMemo(() => {
    const flush = () => {
      const { args } = state.current;
      state.current.timer = undefined;
      state.current.last = performance.now();
      if (args) latest.current(...args);
    };
    return (...args: A) => {
      state.current.args = args;
      const elapsed = performance.now() - state.current.last;
      if (elapsed >= interval && state.current.timer === undefined) {
        flush();
      } else if (state.current.timer === undefined) {
        state.current.timer = window.setTimeout(flush, interval - Math.min(elapsed, interval));
      }
    };
  }, [interval]);
}
