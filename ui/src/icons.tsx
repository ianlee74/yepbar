const PATHS = {
  refresh: "M13.5 8a5.5 5.5 0 1 1-1.6-3.9M13.5 1.5v3h-3",
  pin: "M9.5 1.5l5 5-2 .5-3 3 .3 3.2-6.5-6.5 3.2.3 3-3zM5 11l-3.5 3.5",
  minimize: "M3 8.5h10",
  close: "M3.5 3.5l9 9M12.5 3.5l-9 9",
  settings: "M2 4.5h7M13 4.5h1M2 11.5h1M7 11.5h7M11 2.7v3.6M5 9.7v3.6",
};
export const Icon = ({ name, spin }: { name: keyof typeof PATHS; spin?: boolean }) => (
  <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" className={spin ? "spin" : undefined}>
    <path d={PATHS[name]} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);
/** The app icon, from branding/yepbar-app.svg. Drawn here because the page may not load data: pictures. */
export const Logo = () => (
  <svg className="logo" viewBox="8 8 240 240" width="20" height="20" aria-hidden="true">
    <rect x="8" y="8" width="240" height="240" rx="54" fill="#1d2233" />
    <g transform="translate(48 57) scale(10)">
      <path d="M3 4.4L6 7.4L12 1.4" fill="none" stroke="#ffb21f" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round" />
      <rect x="1" y="11" width="14" height="3" rx="1.5" fill="#ffb21f" />
    </g>
  </svg>
);
