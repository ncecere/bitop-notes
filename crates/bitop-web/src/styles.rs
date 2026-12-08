pub const APP_CSS: &str = r#"
:root {
  --bg: #0f1117;
  --surface: #171a23;
  --surface-2: #1f2431;
  --border: #2a3040;
  --text: #e8ecf5;
  --muted: #939db5;
  --accent: #7c8cff;
  --accent-strong: #6374ff;
  --accent-soft: rgba(124, 140, 255, 0.14);
  --green: #3ddc97;
  --amber: #f5b951;
  --red: #ff6b7a;
  --radius: 12px;
  --font-sans: -apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", Roboto, sans-serif;
  --font-mono: ui-monospace, "SFMono-Regular", Menlo, Monaco, Consolas, monospace;
}

@media (prefers-color-scheme: light) {
  :root {
    --bg: #f6f7fb;
    --surface: #ffffff;
    --surface-2: #eef1f7;
    --border: #dce1ec;
    --text: #161925;
    --muted: #5a647a;
    --accent: #4c5df0;
    --accent-strong: #394ae0;
    --accent-soft: rgba(76, 93, 240, 0.1);
    --green: #149960;
    --amber: #b87b0b;
    --red: #d63649;
  }
}

* { box-sizing: border-box; }
html, body {
  margin: 0;
  padding: 0;
  background: var(--bg);
  color: var(--text);
  font-family: var(--font-sans);
  line-height: 1.55;
  -webkit-font-smoothing: antialiased;
}
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }

.topbar {
  position: sticky;
  top: 0;
  z-index: 20;
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.75rem 1rem;
  background: color-mix(in srgb, var(--surface) 92%, transparent);
  backdrop-filter: blur(12px);
  border-bottom: 1px solid var(--border);
}
.brand {
  font-weight: 700;
  font-size: 1rem;
  letter-spacing: -0.02em;
  color: var(--text);
  white-space: nowrap;
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
}
.brand-dot {
  width: 10px;
  height: 10px;
  border-radius: 999px;
  background: var(--accent);
  display: inline-block;
}
.search-form {
  flex: 1;
  max-width: 440px;
}
.search-input {
  width: 100%;
  padding: 0.48rem 0.8rem;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  font-size: 0.92rem;
}
.search-input:focus {
  outline: 2px solid var(--accent);
  border-color: transparent;
}
.topbar-actions {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  margin-left: auto;
}

.layout {
  display: grid;
  grid-template-columns: 240px minmax(0, 1fr);
  min-height: calc(100vh - 57px);
}
.sidebar {
  border-right: 1px solid var(--border);
  padding: 1rem 0.85rem;
  background: var(--surface);
  display: flex;
  flex-direction: column;
  gap: 1.25rem;
}
.nav-section-title {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--muted);
  font-weight: 600;
  margin: 0 0 0.45rem 0.5rem;
}
.nav-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
}
.nav-link {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.48rem 0.65rem;
  border-radius: 8px;
  color: var(--text);
  font-size: 0.92rem;
}
.nav-link:hover, .nav-link.active {
  background: var(--accent-soft);
  color: var(--accent);
  text-decoration: none;
}
.badge {
  font-size: 0.75rem;
  padding: 0.1rem 0.48rem;
  border-radius: 999px;
  background: var(--surface-2);
  color: var(--muted);
  border: 1px solid var(--border);
}
.badge-mcp {
  background: var(--accent-soft);
  color: var(--accent);
  border-color: transparent;
  font-weight: 600;
}
.badge-web {
  background: rgba(61, 220, 151, 0.14);
  color: var(--green);
  border-color: transparent;
  font-weight: 600;
}
.badge-api {
  background: rgba(245, 185, 81, 0.15);
  color: var(--amber);
  border-color: transparent;
  font-weight: 600;
}

.main {
  padding: 1.25rem 1.5rem 5rem;
  max-width: 980px;
  width: 100%;
  margin: 0 auto;
}

.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 1.1rem 1.2rem;
  margin-bottom: 1rem;
}
.card-title {
  margin: 0 0 0.75rem 0;
  font-size: 1rem;
  font-weight: 650;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.para-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 0.7rem;
  margin-bottom: 1.1rem;
}
.para-tile {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.9rem 1rem;
  border-radius: var(--radius);
  background: var(--surface);
  border: 1px solid var(--border);
  color: var(--text);
}
.para-tile:hover {
  border-color: var(--accent);
  text-decoration: none;
}
.para-tile-count {
  font-size: 1.5rem;
  font-weight: 700;
  line-height: 1.1;
}
.para-tile-label {
  font-size: 0.88rem;
  font-weight: 600;
}
.para-tile-folder {
  font-size: 0.76rem;
  color: var(--muted);
  font-family: var(--font-mono);
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.35rem;
  padding: 0.45rem 0.85rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  font-size: 0.88rem;
  font-weight: 550;
  cursor: pointer;
  white-space: nowrap;
}
.btn:hover {
  border-color: var(--accent);
  text-decoration: none;
}
.btn-primary {
  background: var(--accent-strong);
  border-color: var(--accent-strong);
  color: #fff;
}
.btn-primary:hover {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}
.btn-danger {
  color: var(--red);
  border-color: color-mix(in srgb, var(--red) 45%, var(--border));
}

.form-grid {
  display: flex;
  flex-direction: column;
  gap: 0.7rem;
}
.form-row {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 0.7rem;
}
.input, .textarea, .select {
  width: 100%;
  padding: 0.58rem 0.75rem;
  border-radius: 8px;
  border: 1px solid var(--border);
  background: var(--surface-2);
  color: var(--text);
  font-size: 0.94rem;
  font-family: var(--font-sans);
}
.textarea {
  font-family: var(--font-mono);
  font-size: 0.9rem;
  min-height: 110px;
  resize: vertical;
}
.textarea-editor {
  min-height: 55vh;
  line-height: 1.6;
}
.input:focus, .textarea:focus, .select:focus {
  outline: 2px solid var(--accent);
  border-color: transparent;
}
.label {
  display: block;
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--muted);
  margin-bottom: 0.25rem;
}

.note-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
}
.note-item {
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  padding: 0.75rem 0;
  border-bottom: 1px solid var(--border);
}
.note-item:last-child { border-bottom: none; }
.note-item-title {
  font-weight: 620;
  color: var(--text);
  font-size: 0.98rem;
}
.note-item-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
  font-size: 0.8rem;
  color: var(--muted);
}
.mono { font-family: var(--font-mono); font-size: 0.82rem; }
.tag-chip {
  font-size: 0.76rem;
  padding: 0.1rem 0.48rem;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
}
.tag-chip:hover { text-decoration: none; filter: brightness(1.1); }

.note-header {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 0.75rem;
  margin-bottom: 1rem;
  padding-bottom: 0.9rem;
  border-bottom: 1px solid var(--border);
}
.note-title { margin: 0 0 0.3rem 0; font-size: 1.55rem; line-height: 1.25; }
.note-actions { display: flex; flex-wrap: wrap; gap: 0.45rem; }

.prose h1, .prose h2, .prose h3, .prose h4 {
  margin-top: 1.35rem;
  margin-bottom: 0.55rem;
  line-height: 1.3;
}
.prose h1 { font-size: 1.45rem; }
.prose h2 { font-size: 1.22rem; border-bottom: 1px solid var(--border); padding-bottom: 0.25rem; }
.prose pre {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.85rem 1rem;
  overflow-x: auto;
  font-family: var(--font-mono);
  font-size: 0.86rem;
}
.prose code {
  font-family: var(--font-mono);
  font-size: 0.88em;
  background: var(--surface-2);
  padding: 0.12rem 0.32rem;
  border-radius: 5px;
}
.prose pre code { background: transparent; padding: 0; }
.prose blockquote {
  margin: 0.9rem 0;
  padding: 0.3rem 0.9rem;
  border-left: 3px solid var(--accent);
  color: var(--muted);
}
.prose table {
  width: 100%;
  border-collapse: collapse;
  margin: 0.9rem 0;
  font-size: 0.9rem;
}
.prose th, .prose td {
  border: 1px solid var(--border);
  padding: 0.45rem 0.65rem;
  text-align: left;
}
.prose th { background: var(--surface-2); }

.alert {
  padding: 0.75rem 0.95rem;
  border-radius: 8px;
  margin-bottom: 1rem;
  border: 1px solid var(--border);
  background: var(--surface-2);
}
.alert-error {
  border-color: color-mix(in srgb, var(--red) 60%, var(--border));
  color: var(--red);
}

.mobile-nav {
  display: none;
}

.login-shell {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.25rem;
}
.login-card {
  width: 100%;
  max-width: 390px;
}

@media (max-width: 820px) {
  .layout { grid-template-columns: 1fr; }
  .sidebar { display: none; }
  .main { padding: 1rem 0.9rem 5.5rem; }
  .form-row { grid-template-columns: 1fr; }
  .topbar-actions .hide-mobile { display: none; }
  .mobile-nav {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 30;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    background: color-mix(in srgb, var(--surface) 95%, transparent);
    backdrop-filter: blur(12px);
    border-top: 1px solid var(--border);
    padding: 0.4rem 0.25rem env(safe-area-inset-bottom, 0.4rem);
  }
  .mobile-nav a {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.12rem;
    font-size: 0.72rem;
    color: var(--muted);
    padding: 0.3rem 0.15rem;
    border-radius: 8px;
  }
  .mobile-nav a.active, .mobile-nav a:hover {
    color: var(--accent);
    text-decoration: none;
  }
}
"#;
