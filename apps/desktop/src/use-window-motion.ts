import { useEffect } from 'react';

// Visibility affects presentation only; native connections and queues keep running.
export function useWindowMotion() {
  useEffect(() => {
    const root = document.documentElement;
    const previous = root.dataset.motionPaused;
    const sync = () => { root.dataset.motionPaused = String(document.hidden); };
    sync();
    document.addEventListener('visibilitychange', sync);
    return () => {
      document.removeEventListener('visibilitychange', sync);
      if (previous === undefined) delete root.dataset.motionPaused;
      else root.dataset.motionPaused = previous;
    };
  }, []);
}
