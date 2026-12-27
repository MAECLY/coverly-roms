import { useEffect, useState } from 'react';

const now = () => Math.floor(Date.now() / 1000);

/** The time in Unix seconds, read again every `ms`: what says «hace 4
 * min» grows old on screen by itself. */
export function useNow(ms: number): number {
  const [at, setAt] = useState(now);
  useEffect(() => {
    const timer = window.setInterval(() => setAt(now()), ms);
    return () => window.clearInterval(timer);
  }, [ms]);
  return at;
}
