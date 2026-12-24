import { useEffect, useState } from "react";

/** "Saturday, December 5" in the reader's locale. */
const today = () =>
  new Date().toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
  });

/** Today's date. It rolls over at midnight and when the window comes back; an
 * unchanged date leaves the page alone. */
export default function useToday(): string {
  const [date, setDate] = useState(today);
  useEffect(() => {
    const check = () => setDate(today());
    const timer = setInterval(check, 30000);
    window.addEventListener("focus", check);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
    };
  }, []);
  return date;
}

/** Draws the page again when the window comes back, so "3h ago" is right. */
export function useNow() {
  const [, setNow] = useState(0);
  useEffect(() => {
    const redraw = () => setNow(Date.now());
    window.addEventListener("focus", redraw);
    return () => window.removeEventListener("focus", redraw);
  }, []);
}
