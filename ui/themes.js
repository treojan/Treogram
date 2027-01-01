// Treogram themes. One palette per theme, shared by the sidebar (ui/sidebar.html) and the
// Instagram page (ui/instagram.js), which maps it onto Instagram's own CSS variables.
// "instagram" is the odd one out: it changes nothing and follows Instagram's light/dark setting.
//
// Keys:  bg      main background            surface  cards, menus, the chat panes
//        hi      hover / highlight          btn      secondary buttons, inputs
//        press   pressed buttons, avatars   sep      dividers
//        text / sub / dim   primary, secondary, tertiary text
//        accent / accent2   buttons, links, your own message bubbles (and their hover)
//        bubble  other people's message bubbles
//        ring    the gradient on the logo and on hearted chats
var TREO_THEMES = [
  { id: "instagram", name: "Instagram", note: "Follows Instagram" },
  { id: "midnight", name: "Midnight", mode: "dark",
    bg: "#0f1117", surface: "#161922", hi: "#1d212d", btn: "#242938", press: "#2f3548", sep: "#232736",
    text: "#e8eaf2", sub: "#9097ad", dim: "#646b82", accent: "#5b6cff", accent2: "#7383ff", bubble: "#212534",
    ring: "linear-gradient(45deg,#7dd3fc,#5b6cff 45%,#a78bfa 70%,#f472b6)" },
  { id: "grape", name: "Grape", mode: "dark",
    bg: "#1b1828", surface: "#221e33", hi: "#2a253f", btn: "#332d4b", press: "#40385d", sep: "#2f2945",
    text: "#f1edff", sub: "#a99fc9", dim: "#776d99", accent: "#9333ea", accent2: "#a855f7", bubble: "#2e2843",
    ring: "linear-gradient(45deg,#f0abfc,#c084fc 40%,#9333ea 70%,#6366f1)" },
  { id: "ocean", name: "Ocean", mode: "dark",
    bg: "#06141e", surface: "#0b1e2b", hi: "#10293a", btn: "#153347", press: "#1c4058", sep: "#142d3d",
    text: "#e3f4ff", sub: "#8fb3c7", dim: "#5f8195", accent: "#0277bd", accent2: "#0391d9", bubble: "#12293a",
    ring: "linear-gradient(45deg,#67e8f9,#22d3ee 30%,#0ea5e9 60%,#2563eb)" },
  { id: "forest", name: "Forest", mode: "dark",
    bg: "#0c140f", surface: "#121d16", hi: "#18271d", btn: "#1f3125", press: "#283e2f", sep: "#1c2b21",
    text: "#e6f2e8", sub: "#9bb5a2", dim: "#6a8571", accent: "#15803d", accent2: "#16a34a", bubble: "#1a2a1f",
    ring: "linear-gradient(45deg,#d9f99d,#84cc16 35%,#22c55e 65%,#0d9488)" },
  { id: "ember", name: "Ember", mode: "dark",
    bg: "#170d11", surface: "#201318", hi: "#2a1920", btn: "#362029", press: "#452a35", sep: "#311e26",
    text: "#fbe9ee", sub: "#c79aa8", dim: "#8f6a76", accent: "#d9480f", accent2: "#f0601e", bubble: "#2d1b23",
    ring: "linear-gradient(45deg,#fde68a,#fbbf24 25%,#f97316 55%,#e11d48)" },
  { id: "neon", name: "Neon", mode: "dark",
    bg: "#06060a", surface: "#0d0d15", hi: "#14141f", btn: "#1b1b29", press: "#252536", sep: "#1a1a27",
    text: "#effff8", sub: "#8fb8a8", dim: "#5d7a70", accent: "#c026d3", accent2: "#d946ef", bubble: "#15152a",
    ring: "linear-gradient(45deg,#22d3ee,#34d399 35%,#d946ef 70%,#f0abfc)" },
  { id: "graphite", name: "Graphite", mode: "dark",
    bg: "#18181b", surface: "#1f1f23", hi: "#27272a", btn: "#2e2e33", press: "#3a3a40", sep: "#2c2c31",
    text: "#f4f4f5", sub: "#a1a1aa", dim: "#71717a", accent: "#52525b", accent2: "#63636d", bubble: "#2a2a2f",
    ring: "linear-gradient(45deg,#e4e4e7,#a1a1aa 50%,#52525b)" },
  { id: "sakura", name: "Sakura", mode: "light",
    bg: "#fff8fb", surface: "#fff0f5", hi: "#ffe6ef", btn: "#ffdde9", press: "#fbc8da", sep: "#f5d6e1",
    text: "#3a1d2b", sub: "#8f6577", dim: "#b8909f", accent: "#d63a72", accent2: "#c02a62", bubble: "#ffe3ee",
    ring: "linear-gradient(45deg,#fecdd3,#fb7185 40%,#ec4899 70%,#c026d3)" },
  { id: "latte", name: "Latte", mode: "light",
    bg: "#fbf7f2", surface: "#f5eee5", hi: "#efe5d8", btn: "#e9ddcd", press: "#dfcdb6", sep: "#e7dbca",
    text: "#3b2f25", sub: "#85715f", dim: "#ab9886", accent: "#9a4a24", accent2: "#833d1c", bubble: "#efe5d8",
    ring: "linear-gradient(45deg,#fcd9a8,#f4a261 40%,#c2703d 70%,#7c4a2d)" },
  { id: "arctic", name: "Arctic", mode: "light",
    bg: "#f6f9fc", surface: "#edf2f8", hi: "#e3eaf3", btn: "#dae3ee", press: "#c9d6e6", sep: "#dce4ee",
    text: "#142033", sub: "#5b6b82", dim: "#8b99ad", accent: "#2563eb", accent2: "#1d4ed8", bubble: "#e3eaf3",
    ring: "linear-gradient(45deg,#a5f3fc,#38bdf8 35%,#3b82f6 65%,#6366f1)" },
  { id: "mint", name: "Mint", mode: "light",
    bg: "#f5fbf8", surface: "#ebf6f0", hi: "#dff0e7", btn: "#d4eadf", press: "#bfdccd", sep: "#d6e9de",
    text: "#13291f", sub: "#557365", dim: "#86a395", accent: "#0f7a55", accent2: "#0b6646", bubble: "#dff0e7",
    ring: "linear-gradient(45deg,#d9f99d,#6ee7b7 40%,#10b981 70%,#0f766e)" },
];

// Local UTC window, shared by Settings, the sidebar, and both Instagram
// pages. Keep the array identity so views left open overnight stay in sync.
var TREO_BLOOD = (() => {
  const start = Date.UTC(2027, 0, 1), end = Date.UTC(2027, 1, 1);
  const theme = {
    id: "blood", name: "Blood", mode: "dark",
    bg: "#110a0e", surface: "#1c1016", hi: "#2d161f", btn: "#3b1c26", press: "#552333", sep: "#44212e",
    text: "#fff4f3", sub: "#deb9bf", dim: "#c394a1", accent: "#d02b4e", accent2: "#bc1c42", bubble: "#361b26",
    link: "#ff879d", ring: "linear-gradient(138deg,#ffb18e,#ff4867 38%,#ce123d 65%,#6b0e32)"
  };
  function active() { const now = Date.now(); return now >= start && now < end; }
  function sync() {
    const available = active(), index = TREO_THEMES.findIndex(t => t.id === theme.id);
    if (available && index < 0) TREO_THEMES.splice(2, 0, theme);
    if (!available && index >= 0) TREO_THEMES.splice(index, 1);
    return available;
  }
  sync();
  return {active, sync};
})();
