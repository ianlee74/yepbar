const PATHS = {
  refresh: "M13.5 8a5.5 5.5 0 1 1-1.6-3.9M13.5 1.5v3h-3",
  pin: "M9.5 1.5l5 5-2 .5-3 3 .3 3.2-6.5-6.5 3.2.3 3-3zM5 11l-3.5 3.5",
  settings: "M2 4.5h7M13 4.5h1M2 11.5h1M7 11.5h7M11 2.7v3.6M5 9.7v3.6",
};
export const Icon = ({ name, spin }: { name: keyof typeof PATHS; spin?: boolean }) => (
  <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" className={spin ? "spin" : undefined}>
    <path d={PATHS[name]} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);
