pub const APP_CSS: &str = r#"
:root {
  --bg-primary: #1e1e1e;
  --bg-secondary: #252527;
  --bg-ribbon: #18181a;
  --bg-elevated: #2c2c31;
  --bg-hover: rgba(255, 255, 255, 0.07);
  --bg-active: rgba(168, 130, 255, 0.18);
  --bg-code: #27272c;
  --border: #36363c;
  --border-subtle: #2c2c32;
  --text: #dcddde;
  --text-strong: #f2f3f5;
  --text-muted: #a6abb4;
  --text-faint: #898f9a;
  --accent: #b392ff;
  --accent-strong: #7f6df2;
  --accent-soft: rgba(168, 130, 255, 0.16);
  --green: #44cf6e;
  --amber: #e0af68;
  --red: #ff7a90;
  --red-soft: rgba(255, 122, 144, 0.14);
  --mark-bg: rgba(224, 175, 104, 0.28);
  --hl-kw: #c792ea;
  --hl-str: #9ece6a;
  --hl-num: #ff9e64;
  --hl-cmt: #737aa2;
  --hl-type: #7dcfff;
  --hl-key: #7aa2f7;
  --md-em: #d5c6ff;
  --md-syntax: #9097a8;
  --graph-edge: #6f7589;
  --kb-offset: 0px;
  --shadow-lg: 0 20px 56px rgba(0, 0, 0, 0.55);
  --shadow-md: 0 10px 28px rgba(0, 0, 0, 0.42);
  --backdrop: rgba(0, 0, 0, 0.55);
  --font-sans: -apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", Roboto, sans-serif;
  --font-mono: ui-monospace, "JetBrains Mono", "SFMono-Regular", Menlo, Consolas, monospace;
}

@media (prefers-color-scheme: light) {
  :root:not([data-theme="dark"]) {
    --bg-primary: #ffffff;
    --bg-secondary: #f5f6f8;
    --bg-ribbon: #eceef1;
    --bg-elevated: #ffffff;
    --bg-hover: rgba(0, 0, 0, 0.05);
    --bg-active: rgba(105, 86, 205, 0.12);
    --bg-code: #f2f3f7;
    --border: #dcdfe6;
    --border-subtle: #e8eaef;
    --text: #23252a;
    --text-strong: #111215;
    --text-muted: #525763;
    --text-faint: #626875;
    --accent: #6552c8;
    --accent-strong: #5542b8;
    --accent-soft: rgba(101, 82, 200, 0.11);
    --green: #198754;
    --amber: #a16207;
    --red: #c92a42;
    --red-soft: rgba(201, 42, 66, 0.1);
    --mark-bg: rgba(250, 204, 21, 0.36);
    --hl-kw: #7c3aed;
    --hl-str: #15803d;
    --hl-num: #c2410c;
    --hl-cmt: #6b7280;
    --hl-type: #0369a1;
    --hl-key: #1d4ed8;
    --md-em: #5b48b8;
    --md-syntax: #606776;
    --graph-edge: #868e9e;
    --shadow-lg: 0 20px 48px rgba(15, 23, 42, 0.16);
    --shadow-md: 0 8px 24px rgba(15, 23, 42, 0.12);
    --backdrop: rgba(15, 23, 42, 0.35);
  }
}

:root[data-theme="light"] {
  --bg-primary: #ffffff;
  --bg-secondary: #f5f6f8;
  --bg-ribbon: #eceef1;
  --bg-elevated: #ffffff;
  --bg-hover: rgba(0, 0, 0, 0.05);
  --bg-active: rgba(105, 86, 205, 0.12);
  --bg-code: #f2f3f7;
  --border: #dcdfe6;
  --border-subtle: #e8eaef;
  --text: #23252a;
  --text-strong: #111215;
  --text-muted: #525763;
  --text-faint: #626875;
  --accent: #6552c8;
  --accent-strong: #5542b8;
  --accent-soft: rgba(101, 82, 200, 0.11);
  --green: #198754;
  --amber: #a16207;
  --red: #c92a42;
  --red-soft: rgba(201, 42, 66, 0.1);
  --mark-bg: rgba(250, 204, 21, 0.36);
  --hl-kw: #7c3aed;
  --hl-str: #15803d;
  --hl-num: #c2410c;
  --hl-cmt: #6b7280;
  --hl-type: #0369a1;
  --hl-key: #1d4ed8;
  --md-em: #5b48b8;
  --md-syntax: #606776;
  --graph-edge: #868e9e;
  --shadow-lg: 0 20px 48px rgba(15, 23, 42, 0.16);
  --shadow-md: 0 8px 24px rgba(15, 23, 42, 0.12);
  --backdrop: rgba(15, 23, 42, 0.35);
}

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after {
    animation-duration: 0.01ms !important;
    animation-iteration-count: 1 !important;
    transition-duration: 0.01ms !important;
    scroll-behavior: auto !important;
  }
}

* { box-sizing: border-box; }
html, body {
  margin: 0;
  padding: 0;
  height: 100%;
  background: var(--bg-primary);
  color: var(--text);
  font-family: var(--font-sans);
  font-size: 15px;
  line-height: 1.65;
  -webkit-font-smoothing: antialiased;
}
a { color: var(--accent); text-decoration: none; }
a:hover { text-decoration: underline; }
:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* Accessible skip link (visually hidden until keyboard focus) */
.skip-link {
  position: fixed;
  top: -64px;
  left: 0.75rem;
  z-index: 120;
  padding: 0.5rem 0.9rem;
  border-radius: 7px;
  background: var(--accent);
  color: #ffffff;
  font-size: 0.85rem;
  font-weight: 600;
  text-decoration: none;
  box-shadow: var(--shadow-md);
  transition: top 0.12s ease;
}
.skip-link:focus {
  top: 0.75rem;
  outline: 2px solid var(--text-strong);
  outline-offset: 2px;
}

/* ---------- Obsidian 3-pane workspace ---------- */
.workspace {
  display: grid;
  grid-template-columns: 44px 280px minmax(0, 1fr) 256px;
  height: 100dvh;
  overflow: hidden;
}
.workspace.inspector-hidden {
  grid-template-columns: 44px 280px minmax(0, 1fr);
}
.workspace.inspector-hidden .inspector { display: none; }

/* Left Icon Ribbon */
.ribbon {
  background: var(--bg-ribbon);
  border-right: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 0.5rem 0;
  gap: 0.25rem;
  z-index: 20;
}
.ribbon-btn {
  width: 32px;
  height: 32px;
  border-radius: 6px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
  text-decoration: none;
}
.ribbon-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
  text-decoration: none;
}
.ribbon-btn.active {
  background: var(--bg-active);
  color: var(--accent);
}
.ribbon-spacer { flex: 1; }

/* Left File Explorer */
.explorer {
  background: var(--bg-secondary);
  border-right: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  min-height: 0;
  user-select: none;
}
.explorer-header {
  height: 40px;
  padding: 0 0.6rem 0 0.8rem;
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}
.vault-name {
  font-size: 0.84rem;
  font-weight: 650;
  color: var(--text-strong);
  letter-spacing: -0.01em;
  display: inline-flex;
  align-items: center;
  gap: 0.42rem;
}
.vault-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  background: var(--accent);
}
.explorer-actions {
  display: flex;
  align-items: center;
  gap: 0.12rem;
}

.icon-btn {
  height: 28px;
  min-width: 28px;
  padding: 0 0.48rem;
  border-radius: 6px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.32rem;
  cursor: pointer;
  font-size: 0.8rem;
  font-family: var(--font-sans);
  white-space: nowrap;
}
.icon-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
  text-decoration: none;
}
.icon-btn.active {
  background: var(--bg-active);
  color: var(--accent);
}
.icon-btn.starred {
  color: var(--amber);
}
.icon-btn.primary {
  background: var(--accent-strong);
  color: #fff;
  padding: 0 0.72rem;
  font-weight: 560;
}
.icon-btn.primary:hover {
  background: var(--accent);
  color: #fff;
}
.icon-btn.danger {
  color: var(--red);
}
.icon-btn.danger:hover {
  background: var(--red-soft);
  color: var(--red);
}

.explorer-filter {
  padding: 0.45rem 0.55rem;
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}
.filter-input {
  width: 100%;
  padding: 0.34rem 0.58rem;
  border-radius: 5px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-primary);
  color: var(--text);
  font-size: 0.82rem;
  font-family: var(--font-sans);
}

.tree-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 0.4rem 0.35rem 1.5rem;
}
.starred-section {
  margin-bottom: 0.55rem;
  padding-bottom: 0.45rem;
  border-bottom: 1px solid var(--border-subtle);
}
.starred-label {
  display: flex;
  align-items: center;
  gap: 0.35rem;
  font-size: 0.7rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--amber);
  font-weight: 650;
  padding: 0.15rem 0.45rem 0.25rem;
}
.tree-folder {
  margin-bottom: 0.1rem;
}
.tree-folder summary {
  list-style: none;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 0.3rem;
  padding: 0.24rem 0.4rem;
  border-radius: 5px;
  font-size: 0.81rem;
  font-weight: 580;
  color: var(--text-muted);
}
.tree-folder summary::-webkit-details-marker { display: none; }
.tree-folder summary:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}
.tree-chevron {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 14px;
  height: 14px;
  color: var(--text-faint);
  transition: transform 0.12s ease;
  flex-shrink: 0;
}
.tree-folder[open] > summary .tree-chevron {
  transform: rotate(90deg);
}
.tree-folder-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.tree-folder-right {
  margin-left: auto;
  display: inline-flex;
  align-items: center;
  gap: 0.2rem;
}
.tree-count {
  font-size: 0.72rem;
  color: var(--text-faint);
  font-weight: 450;
}
.tree-add {
  opacity: 0;
  width: 20px;
  height: 20px;
  border-radius: 4px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
}
.tree-folder summary:hover .tree-add,
.tree-add:focus-visible {
  opacity: 1;
}
@media (hover: none) {
  .tree-add { opacity: 0.85; width: 28px; height: 28px; }
}
.tree-add:hover {
  background: var(--bg-active);
  color: var(--accent);
  text-decoration: none;
}

.tree-branch {
  margin: 0.06rem 0 0.2rem 0.72rem;
  padding: 0 0 0 0.42rem;
  border-left: 1px solid var(--border-subtle);
}
.tree-files {
  list-style: none;
  margin: 0;
  padding: 0;
}
.tree-file a {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  padding: 0.24rem 0.45rem;
  border-radius: 5px;
  font-size: 0.83rem;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tree-file a svg { flex-shrink: 0; color: var(--text-faint); }
.tree-file a:hover {
  background: var(--bg-hover);
  text-decoration: none;
}
.tree-file a.active {
  background: var(--bg-active);
  color: var(--accent);
  font-weight: 560;
}
.tree-file a.active svg { color: var(--accent); }
.tree-empty {
  font-size: 0.76rem;
  color: var(--text-faint);
  padding: 0.14rem 0.45rem;
  font-style: italic;
}

.explorer-footer {
  padding: 0.45rem 0.75rem;
  border-top: 1px solid var(--border-subtle);
  font-size: 0.74rem;
  color: var(--text-muted);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  flex-shrink: 0;
}

/* Center Reading / Writing Canvas */
.canvas-pane {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  background: var(--bg-primary);
}
.pane-bar {
  height: 42px;
  padding: 0 0.75rem;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  flex-shrink: 0;
}
.breadcrumb {
  display: flex;
  align-items: center;
  gap: 0.3rem;
  font-size: 0.83rem;
  color: var(--text-muted);
  min-width: 0;
  flex: 1;
}
.breadcrumb a {
  color: var(--text-muted);
  white-space: nowrap;
  flex-shrink: 0;
}
.breadcrumb a:hover { color: var(--text-strong); text-decoration: none; }
.breadcrumb-title {
  color: var(--text-strong);
  font-weight: 580;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pane-actions {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  flex-shrink: 0;
}
.mode-group {
  display: inline-flex;
  background: var(--bg-secondary);
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  padding: 2px;
  gap: 1px;
}

/* Overflow note-actions dropdown */
.menu-wrap {
  position: relative;
}
.menu-wrap summary {
  list-style: none;
}
.menu-wrap summary::-webkit-details-marker { display: none; }
.menu-popover {
  position: absolute;
  right: 0;
  top: calc(100% + 4px);
  min-width: 204px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 8px;
  box-shadow: var(--shadow-md);
  padding: 0.3rem;
  z-index: 60;
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
}
.menu-item {
  width: 100%;
  border: none;
  background: transparent;
  color: var(--text);
  font-family: var(--font-sans);
  font-size: 0.84rem;
  padding: 0.45rem 0.6rem;
  border-radius: 5px;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 0.5rem;
  text-align: left;
  text-decoration: none;
}
.menu-item:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
  text-decoration: none;
}
.menu-item.danger { color: var(--red); }
.menu-item.danger:hover { background: var(--red-soft); }
.menu-sep {
  height: 1px;
  background: var(--border-subtle);
  margin: 0.25rem 0;
}

.canvas-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 2rem 2.4rem 4.5rem;
  min-width: 0;
}
.page-measure {
  max-width: 740px;
  margin: 0 auto;
  min-width: 0;
}

/* Daily Prev/Next nav strip */
.daily-nav {
  display: flex;
  align-items: center;
  gap: 0.4rem;
  margin-bottom: 0.9rem;
  font-size: 0.8rem;
}

/* Obsidian-style Document Title FIRST, then collapsible Properties */
.doc-title {
  margin: 0 0 0.85rem 0;
  font-size: 2rem;
  font-weight: 700;
  letter-spacing: -0.025em;
  line-height: 1.22;
  color: var(--text-strong);
  overflow-wrap: anywhere;
}

.properties {
  margin-bottom: 1.5rem;
  border-top: 1px solid var(--border-subtle);
  border-bottom: 1px solid var(--border-subtle);
  padding: 0.45rem 0;
  font-size: 0.83rem;
}
.properties > summary {
  list-style: none;
  cursor: pointer;
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--text-muted);
  font-weight: 620;
  display: flex;
  align-items: center;
  gap: 0.35rem;
  padding: 0.18rem 0;
}
.properties > summary::-webkit-details-marker { display: none; }
.properties .prop-chevron {
  display: inline-flex;
  transition: transform 0.12s ease;
}
.properties[open] > summary .prop-chevron {
  transform: rotate(90deg);
}
.prop-grid {
  margin-top: 0.35rem;
}
.prop-row {
  display: grid;
  grid-template-columns: 112px minmax(0, 1fr);
  gap: 0.5rem;
  padding: 0.22rem 0;
  align-items: center;
}
.prop-key {
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: 0.78rem;
  overflow: hidden;
  text-overflow: ellipsis;
}
.prop-val {
  color: var(--text);
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  align-items: center;
  min-width: 0;
}
.prop-add-details {
  margin-top: 0.32rem;
}
.prop-add-trigger {
  list-style: none;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  font-size: 0.76rem;
  color: var(--text-muted);
  padding: 0.18rem 0.4rem;
  border-radius: 4px;
}
.prop-add-trigger::-webkit-details-marker { display: none; }
.prop-add-trigger:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}
.prop-add-form {
  display: flex;
  flex-wrap: wrap;
  gap: 0.45rem;
  margin-top: 0.45rem;
  padding-top: 0.45rem;
  border-top: 1px dashed var(--border-subtle);
  align-items: flex-end;
}
.prop-add-field {
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  min-width: 120px;
  flex: 1;
}
.prop-add-field label {
  font-size: 0.7rem;
  color: var(--text-muted);
  font-weight: 560;
}
.prop-add-form input {
  width: 100%;
  padding: 0.32rem 0.52rem;
  border-radius: 5px;
  border: 1px solid var(--border);
  background: var(--bg-secondary);
  color: var(--text);
  font-size: 0.8rem;
  font-family: var(--font-sans);
}

.tag-pill {
  display: inline-block;
  font-size: 0.76rem;
  padding: 0.05rem 0.46rem;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
}
.tag-pill:hover { text-decoration: none; filter: brightness(1.1); }
.inline-tag {
  text-decoration: none !important;
  font-size: 0.82em;
}

/* Prose Typography (with syntax-highlighted code blocks & inline embeds) */
.prose {
  color: var(--text);
  font-size: 0.98rem;
  line-height: 1.72;
  overflow-wrap: anywhere;
  min-width: 0;
}
.prose > :first-child { margin-top: 0; }
.prose h1, .prose h2, .prose h3, .prose h4 {
  color: var(--text-strong);
  font-weight: 660;
  letter-spacing: -0.015em;
  margin-top: 1.65rem;
  margin-bottom: 0.55rem;
  line-height: 1.3;
  scroll-margin-top: 1.5rem;
}
.prose h1 { font-size: 1.58rem; }
.prose h2 { font-size: 1.28rem; border-bottom: 1px solid var(--border-subtle); padding-bottom: 0.25rem; }
.prose h3 { font-size: 1.08rem; }
.prose p { margin: 0 0 0.95rem 0; }
.prose ul, .prose ol { padding-left: 1.45rem; margin: 0 0 0.95rem 0; }
.prose li { margin-bottom: 0.28rem; }
.prose li:has(> input.task-toggle),
.prose li:has(> input.task-preview) {
  list-style: none;
  margin-left: -1.3rem;
}
.prose input.task-toggle {
  accent-color: var(--accent);
  width: 15px;
  height: 15px;
  margin-right: 0.45rem;
  vertical-align: -2px;
  cursor: pointer;
}
.prose input.task-preview {
  accent-color: var(--accent);
  width: 15px;
  height: 15px;
  margin-right: 0.45rem;
  vertical-align: -2px;
  opacity: 0.78;
}
.prose a {
  color: var(--accent);
  text-decoration: underline;
  text-decoration-color: color-mix(in srgb, var(--accent) 45%, transparent);
  text-underline-offset: 2px;
}
.prose a[title="Create missing note"],
.prose a.wikilink-unresolved {
  color: var(--text-muted);
  text-decoration-style: dashed;
}
.prose a:hover { text-decoration-color: var(--accent); }
.prose mark {
  background: var(--mark-bg);
  color: var(--text-strong);
  padding: 0.05rem 0.24rem;
  border-radius: 3px;
}
.prose code {
  font-family: var(--font-mono);
  font-size: 0.85em;
  background: var(--bg-code);
  padding: 0.13rem 0.34rem;
  border-radius: 4px;
  word-break: break-word;
  overflow-wrap: anywhere;
}
.code-block {
  margin: 1.05rem 0;
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  overflow: hidden;
  background: var(--bg-code);
}
.code-block-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0.3rem 0.75rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-secondary);
  font-size: 0.72rem;
  color: var(--text-muted);
}
.code-lang {
  font-family: var(--font-mono);
  text-transform: lowercase;
}
.code-copy-btn {
  border: 1px solid var(--border);
  background: var(--bg-primary);
  color: var(--text-muted);
  border-radius: 4px;
  padding: 0.12rem 0.45rem;
  font-size: 0.72rem;
  font-family: var(--font-sans);
  cursor: pointer;
}
.code-copy-btn:hover {
  color: var(--text-strong);
  border-color: var(--accent);
}
.prose .code-block pre {
  margin: 0;
  border: none;
  border-radius: 0;
  background: transparent;
  padding: 0.85rem 1rem;
  overflow-x: auto;
}
.prose pre {
  background: var(--bg-code);
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  padding: 0.9rem 1.05rem;
  overflow-x: auto;
  margin: 1.05rem 0;
}
.prose pre code {
  background: transparent;
  padding: 0;
  font-size: 0.85rem;
  line-height: 1.55;
  word-break: normal;
  overflow-wrap: normal;
}
.hl-kw { color: var(--hl-kw); font-weight: 560; }
.hl-str { color: var(--hl-str); }
.hl-num { color: var(--hl-num); }
.hl-cmt { color: var(--hl-cmt); font-style: italic; }
.hl-type { color: var(--hl-type); }
.hl-key { color: var(--hl-key); }

/* Obsidian Inline Note Transclusion Embed Cards */
.embed-card {
  margin: 1rem 0;
  border: 1px solid var(--border);
  border-left: 3px solid var(--accent);
  border-radius: 6px;
  background: var(--bg-secondary);
  overflow: hidden;
}
.embed-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.42rem 0.75rem;
  border-bottom: 1px solid var(--border-subtle);
  font-size: 0.82rem;
}
.embed-title {
  font-weight: 620;
  color: var(--text-strong);
  text-decoration: none !important;
}
.embed-open {
  font-size: 0.74rem;
  color: var(--text-muted);
  text-decoration: none !important;
}
.embed-open:hover { color: var(--accent); }
.embed-badge {
  font-size: 0.72rem;
  color: var(--amber);
}
.embed-body {
  padding: 0.75rem 0.9rem;
  font-size: 0.92rem;
}
.embed-body > :last-child { margin-bottom: 0; }
.embed-inline {
  display: inline-flex;
  align-items: center;
  padding: 0.05rem 0.42rem;
  border-radius: 5px;
  border: 1px solid var(--border);
  background: var(--bg-secondary);
  font-size: 0.86em;
}
.embed-inline a { text-decoration: none; }
.math-inline {
  font-family: Georgia, "Times New Roman", serif;
  font-style: italic;
  padding: 0.05rem 0.28rem;
  border-radius: 4px;
  background: var(--bg-code);
  color: var(--text-strong);
}
.math-display {
  font-family: Georgia, "Times New Roman", serif;
  font-style: italic;
  font-size: 1.08rem;
  text-align: center;
  margin: 1rem 0;
  padding: 0.75rem 1rem;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-secondary);
  color: var(--text-strong);
  overflow-x: auto;
}
.muted { color: var(--text-muted); }

.prose blockquote {
  margin: 1rem 0;
  padding: 0.25rem 0 0.25rem 1rem;
  border-left: 2px solid var(--accent);
  color: var(--text-muted);
}
.prose img, .embed-img {
  max-width: 100%;
  height: auto;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  margin: 0.65rem 0;
  display: block;
}
.prose hr {
  border: none;
  border-top: 1px solid var(--border);
  margin: 1.5rem 0;
}
.table-wrap {
  width: 100%;
  overflow-x: auto;
  margin: 1.1rem 0;
}
.prose table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.88rem;
}
.prose th, .prose td {
  border: 1px solid var(--border);
  padding: 0.45rem 0.7rem;
  text-align: left;
}
.prose th {
  background: var(--bg-secondary);
  font-weight: 600;
}

/* Obsidian / GFM Callouts */
.markdown-alert {
  padding: 0.75rem 1rem;
  margin: 1.05rem 0;
  border-radius: 6px;
  border-left: 3px solid var(--accent);
  background: var(--accent-soft);
}
.markdown-alert > :last-child { margin-bottom: 0; }
.markdown-alert-title {
  font-weight: 650;
  font-size: 0.86rem;
  margin: 0 0 0.35rem 0;
  color: var(--accent);
  text-transform: capitalize;
}
.markdown-alert-tip { border-left-color: var(--green); background: rgba(68, 207, 110, 0.1); }
.markdown-alert-tip .markdown-alert-title { color: var(--green); }
.markdown-alert-warning { border-left-color: var(--amber); background: rgba(224, 175, 104, 0.12); }
.markdown-alert-warning .markdown-alert-title { color: var(--amber); }
.markdown-alert-caution { border-left-color: var(--red); background: var(--red-soft); }
.markdown-alert-caution .markdown-alert-title { color: var(--red); }

/* Editor & Live Syntax-Highlighted Obsidian Source Mode + Resizable Split Preview */
.editor-shell {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  min-width: 0;
  padding-bottom: var(--kb-offset);
}
.editor-toolbar {
  display: flex;
  align-items: center;
  flex-wrap: nowrap;
  overflow-x: auto;
  scrollbar-width: none;
  gap: 0.14rem;
  padding: 0.32rem 0.75rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-secondary);
  flex-shrink: 0;
}
.editor-toolbar::-webkit-scrollbar { display: none; }
.tb-btn {
  height: 28px;
  min-width: 28px;
  padding: 0 0.42rem;
  border-radius: 5px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 0.25rem;
  cursor: pointer;
  flex-shrink: 0;
  font-family: var(--font-sans);
  font-size: 0.76rem;
}
.tb-btn:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
}
.tb-btn.active {
  background: var(--bg-active);
  color: var(--accent);
}
.tb-sep {
  width: 1px;
  height: 16px;
  background: var(--border);
  margin: 0 0.22rem;
  flex-shrink: 0;
}
.save-status {
  margin-left: auto;
  position: sticky;
  right: 0;
  background: var(--bg-secondary);
  padding: 0.15rem 0.1rem 0.15rem 0.7rem;
  box-shadow: -14px 0 12px var(--bg-secondary);
  font-size: 0.76rem;
  color: var(--text-muted);
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  white-space: nowrap;
  flex-shrink: 0;
}
.save-status.dirty { color: var(--amber); }
.save-status.saved { color: var(--green); }
.save-status.error { color: var(--red); }

/* Conflict Resolution Banner & LCS Diff */
.conflict-bar {
  display: none;
  padding: 0.65rem 1rem;
  border-bottom: 1px solid var(--red);
  background: var(--red-soft);
  font-size: 0.84rem;
  flex-direction: column;
  gap: 0.55rem;
}
.conflict-bar.open { display: flex; }
.conflict-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.45rem;
}
.conflict-diff {
  display: none;
  max-height: 240px;
  overflow: auto;
  background: var(--bg-primary);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 0.6rem 0.75rem;
  font-family: var(--font-mono);
  font-size: 0.78rem;
  white-space: pre-wrap;
  line-height: 1.45;
}
.conflict-diff.open { display: block; }
.diff-add { color: var(--green); display: block; }
.diff-del { color: var(--red); display: block; }
.diff-ctx { color: var(--text-muted); display: block; }

.draft-bar {
  display: none;
  padding: 0.5rem 1rem;
  border-bottom: 1px solid var(--amber);
  background: rgba(224, 175, 104, 0.12);
  font-size: 0.82rem;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}
.draft-bar.open { display: flex; }

.editor-body {
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  --split-ratio: 50%;
}
.editor-body.split {
  grid-template-columns: minmax(0, var(--split-ratio)) 5px minmax(0, 1fr);
}
.editor-col {
  position: relative;
  display: flex;
  flex-direction: column;
  min-height: 0;
  min-width: 0;
  overflow: hidden;
  align-items: center;
}

/* Synchronized Obsidian-style Syntax-Highlighted Markdown Editor Overlay */
.md-editor-wrap {
  position: relative;
  flex: 1;
  width: 100%;
  max-width: 760px;
  min-height: 0;
  overflow: hidden;
  background: var(--bg-primary);
}
.editor-body.split .md-editor-wrap {
  max-width: none;
}
.md-editor-highlight,
.editor-textarea {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  margin: 0;
  border: none;
  padding: 1.5rem 2rem 5rem;
  font-family: var(--font-sans);
  font-size: 0.98rem;
  line-height: 1.72;
  letter-spacing: 0;
  tab-size: 2;
  white-space: pre-wrap;
  word-wrap: break-word;
  overflow-wrap: break-word;
  box-sizing: border-box;
}
.editor-body.split .md-editor-highlight,
.editor-body.split .editor-textarea {
  padding: 1.4rem 1.5rem 5rem;
}
.md-editor-highlight {
  pointer-events: none;
  overflow: hidden;
  color: var(--text);
  background: var(--bg-primary);
  z-index: 1;
}
.editor-textarea {
  position: absolute;
  z-index: 2;
  resize: none;
  overflow-y: auto;
  background: transparent;
  color: transparent;
  -webkit-text-fill-color: transparent;
  caret-color: var(--accent);
}
.editor-textarea::selection {
  background: color-mix(in srgb, var(--accent) 32%, transparent);
  -webkit-text-fill-color: transparent;
}
.editor-textarea:focus { outline: none; }

/* Standalone textarea in /new (no overlay) */
.editor-textarea.plain-textarea {
  position: relative;
  inset: auto;
  height: auto;
  min-height: 55vh;
  background: var(--bg-primary);
  color: var(--text);
  -webkit-text-fill-color: var(--text);
  padding: 0.4rem 0 4rem;
}

/* Live Obsidian Markdown Syntax Colors (zero-width-drift, WCAG AA >= 5.2:1 contrast!) */
.md-syntax { color: var(--md-syntax); opacity: 1; }
.md-h1 { color: var(--text-strong); -webkit-text-stroke: 0.45px currentColor; }
.md-h2 { color: var(--accent); -webkit-text-stroke: 0.35px currentColor; }
.md-h3 { color: var(--text-strong); -webkit-text-stroke: 0.25px currentColor; }
.md-bold { color: var(--text-strong); -webkit-text-stroke: 0.32px currentColor; }
.md-em { color: var(--md-em); }
.md-code { background: var(--bg-code); color: var(--hl-str); border-radius: 3px; }
.md-wiki { color: var(--accent); text-decoration: underline; text-decoration-color: color-mix(in srgb, var(--accent) 45%, transparent); }
.md-mark { background: var(--mark-bg); color: var(--text-strong); border-radius: 2px; }
.md-tag { color: var(--accent); background: var(--accent-soft); border-radius: 3px; }
.md-quote { color: var(--text-muted); }
.md-task { color: var(--green); }
.md-fence { color: var(--hl-cmt); }
.md-fm-key { color: var(--hl-key); }

.split-handle {
  display: none;
  background: var(--border-subtle);
  cursor: col-resize;
  transition: background 0.12s ease;
}
.split-handle:hover, .split-handle.dragging, .split-handle:focus-visible {
  background: var(--accent);
}
.editor-body.split .split-handle { display: block; }

.preview-col {
  display: none;
  min-width: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 1.4rem 1.65rem 5rem;
  background: var(--bg-primary);
}
.editor-body.split .preview-col {
  display: block;
}

/* Mobile in-editor preview mode */
.editor-body.mobile-preview .editor-col { display: none; }
.editor-body.mobile-preview .preview-col {
  display: block;
  border-left: none;
  padding: 1.25rem 1.15rem 5.5rem;
}

/* Wikilink Autocomplete Popover */
.wiki-suggest {
  position: absolute;
  left: 1.25rem;
  top: 0.65rem;
  width: min(360px, calc(100% - 2.5rem));
  max-height: 220px;
  overflow-y: auto;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 8px;
  box-shadow: var(--shadow-md);
  padding: 0.25rem;
  z-index: 40;
  display: none;
}
.wiki-suggest.open { display: block; }
.wiki-suggest-item {
  width: 100%;
  border: none;
  background: transparent;
  color: var(--text);
  text-align: left;
  padding: 0.42rem 0.6rem;
  border-radius: 5px;
  cursor: pointer;
  display: flex;
  flex-direction: column;
  font-family: var(--font-sans);
}
.wiki-suggest-item:hover, .wiki-suggest-item.selected {
  background: var(--bg-active);
  color: var(--text-strong);
}
.wiki-suggest-title { font-size: 0.85rem; font-weight: 560; }
.wiki-suggest-path { font-size: 0.74rem; color: var(--text-muted); font-family: var(--font-mono); }

/* Templates & Search Operators Chips */
.chip-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.35rem;
  margin-bottom: 1rem;
}
.chip-btn {
  border: 1px solid var(--border);
  background: var(--bg-secondary);
  color: var(--text-muted);
  border-radius: 999px;
  padding: 0.2rem 0.62rem;
  font-size: 0.76rem;
  font-family: var(--font-sans);
  cursor: pointer;
}
.chip-btn:hover {
  border-color: var(--accent);
  color: var(--text-strong);
  background: var(--accent-soft);
}

/* Interactive Vault Graph Canvas */
.graph-stage {
  position: relative;
  flex: 1;
  min-height: 0;
  background: var(--bg-primary);
  overflow: hidden;
}
#vault-graph-canvas {
  width: 100%;
  height: 100%;
  display: block;
  cursor: grab;
  touch-action: none;
}
#vault-graph-canvas:active { cursor: grabbing; }
.graph-controls {
  position: absolute;
  top: 0.85rem;
  left: 0.85rem;
  display: flex;
  flex-wrap: wrap;
  gap: 0.4rem;
  align-items: center;
  background: color-mix(in srgb, var(--bg-elevated) 92%, transparent);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.4rem 0.55rem;
  box-shadow: var(--shadow-md);
  z-index: 10;
}
.graph-zoom-group {
  display: inline-flex;
  align-items: center;
  gap: 0.2rem;
}
.graph-zoom-btn {
  min-width: 28px;
  height: 28px;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 0.95rem;
  font-weight: 600;
  line-height: 1;
}
.graph-hint {
  font-size: 0.74rem;
  color: var(--text-muted);
}
.graph-legend {
  position: absolute;
  bottom: 0.85rem;
  left: 0.85rem;
  display: flex;
  flex-wrap: wrap;
  gap: 0.65rem;
  background: color-mix(in srgb, var(--bg-elevated) 90%, transparent);
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  padding: 0.38rem 0.7rem;
  font-size: 0.74rem;
  color: var(--text-muted);
}
.legend-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  display: inline-block;
  margin-right: 0.3rem;
}

/* Bottom Status Bar */
.status-bar {
  height: 27px;
  padding: 0 0.85rem;
  border-top: 1px solid var(--border-subtle);
  background: var(--bg-secondary);
  font-size: 0.74rem;
  color: var(--text-muted);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  flex-shrink: 0;
}
.status-group {
  display: inline-flex;
  align-items: center;
  gap: 0.8rem;
}
.mono { font-family: var(--font-mono); }

/* Right Inspector Pane */
.inspector {
  background: var(--bg-secondary);
  border-left: 1px solid var(--border);
  overflow-y: auto;
  padding: 0.8rem 0.85rem 2.5rem;
  font-size: 0.82rem;
}
.inspector-head-mobile {
  display: none;
  align-items: center;
  justify-content: space-between;
  padding-bottom: 0.6rem;
  margin-bottom: 0.8rem;
  border-bottom: 1px solid var(--border-subtle);
  font-weight: 620;
  color: var(--text-strong);
}
.inspector-section {
  margin-bottom: 1.35rem;
}
.inspector-title {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.07em;
  color: var(--text-muted);
  font-weight: 650;
  margin: 0 0 0.45rem 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
}
.inspector-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.18rem;
}
.inspector-link {
  display: block;
  padding: 0.22rem 0.35rem;
  border-radius: 5px;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.inspector-link:hover {
  background: var(--bg-hover);
  color: var(--text-strong);
  text-decoration: none;
}
.outline-h2 { padding-left: 0.8rem; }
.outline-h3 { padding-left: 1.3rem; font-size: 0.78rem; }
.outline-h4 { padding-left: 1.8rem; font-size: 0.76rem; }

.actor-dot {
  display: inline-block;
  font-size: 0.68rem;
  font-family: var(--font-mono);
  padding: 0.05rem 0.35rem;
  border-radius: 4px;
  text-transform: uppercase;
}
.actor-mcp { background: var(--accent-soft); color: var(--accent); }
.actor-web { background: rgba(68, 207, 110, 0.14); color: var(--green); }
.actor-api { background: rgba(224, 175, 104, 0.16); color: var(--amber); }

.activity-row {
  padding: 0.42rem 0;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 0.14rem;
}
.activity-row:last-child { border-bottom: none; }

/* Inputs & Notices */
.path-input {
  width: 100%;
  border: none;
  border-bottom: 1px solid var(--border);
  background: transparent;
  color: var(--text-strong);
  font-family: var(--font-mono);
  font-size: 0.94rem;
  padding: 0.45rem 0;
  margin-bottom: 1rem;
}
.inline-input {
  width: 100%;
  padding: 0.5rem 0.68rem;
  border-radius: 6px;
  border: 1px solid var(--border);
  background: var(--bg-primary);
  color: var(--text-strong);
  font-size: 0.92rem;
  font-family: var(--font-sans);
}
.field-label {
  display: block;
  font-size: 0.78rem;
  font-weight: 600;
  color: var(--text-muted);
  margin-bottom: 0.25rem;
}

.notice {
  padding: 0.65rem 0.9rem;
  border-radius: 6px;
  font-size: 0.86rem;
  margin-bottom: 1rem;
  border: 1px solid var(--border);
  background: var(--bg-secondary);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.65rem;
}
.notice-error {
  border-color: color-mix(in srgb, var(--red) 60%, var(--border));
  background: var(--red-soft);
  color: var(--red);
}
.notice-ok {
  border-color: color-mix(in srgb, var(--green) 55%, var(--border));
  color: var(--text-strong);
}

.search-hit {
  padding: 0.72rem 0;
  border-bottom: 1px solid var(--border-subtle);
}
.search-hit:last-child { border-bottom: none; }
.search-hit-title { font-size: 0.98rem; font-weight: 600; color: var(--text-strong); }
.search-hit-path { font-family: var(--font-mono); font-size: 0.77rem; color: var(--text-muted); }
.search-hit-snippet { font-size: 0.86rem; color: var(--text-muted); margin-top: 0.22rem; }

/* Modals */
dialog.modal {
  width: min(560px, calc(100vw - 1.5rem));
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-elevated);
  color: var(--text);
  box-shadow: var(--shadow-lg);
  margin-top: 10vh;
}
dialog.modal::backdrop {
  background: var(--backdrop);
  backdrop-filter: blur(2px);
}
.modal-head {
  padding: 0.75rem 1rem;
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 0.9rem;
  font-weight: 620;
  color: var(--text-strong);
}
.modal-body {
  padding: 1rem;
  display: flex;
  flex-direction: column;
  gap: 0.8rem;
}
.switcher-input {
  width: 100%;
  padding: 0.85rem 1rem;
  border: none;
  border-bottom: 1px solid var(--border);
  background: transparent;
  color: var(--text-strong);
  font-size: 0.98rem;
  font-family: var(--font-sans);
}
.switcher-list {
  list-style: none;
  margin: 0;
  padding: 0.35rem;
  max-height: 340px;
  overflow-y: auto;
}
.switcher-list a {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.5rem 0.7rem;
  border-radius: 6px;
  color: var(--text);
  font-size: 0.88rem;
}
.switcher-list li.selected a,
.switcher-list a:hover {
  background: var(--bg-active);
  color: var(--text-strong);
  text-decoration: none;
}
.switcher-hint {
  padding: 0.48rem 0.9rem;
  border-top: 1px solid var(--border-subtle);
  font-size: 0.74rem;
  color: var(--text-muted);
  display: flex;
  justify-content: space-between;
}
kbd {
  font-family: var(--font-mono);
  font-size: 0.72rem;
  padding: 0.06rem 0.34rem;
  border-radius: 4px;
  border: 1px solid var(--border);
  background: var(--bg-primary);
  color: var(--text-muted);
}

.graph-node-panel {
  position: absolute;
  top: 0.85rem;
  right: 0.85rem;
  width: 256px;
  max-height: calc(100% - 5.5rem);
  overflow-y: auto;
  background: color-mix(in srgb, var(--bg-elevated) 92%, transparent);
  border: 1px solid var(--border);
  border-radius: 8px;
  padding: 0.5rem 0.6rem;
  box-shadow: var(--shadow-md);
  z-index: 10;
}
.graph-node-panel summary {
  cursor: pointer;
  font-size: 0.74rem;
  font-weight: 620;
  color: var(--text-muted);
  text-transform: uppercase;
  letter-spacing: 0.05em;
}
.graph-node-list {
  list-style: none;
  margin: 0.4rem 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
}
.graph-node-list a {
  display: flex;
  justify-content: space-between;
  gap: 0.4rem;
  font-size: 0.78rem;
  color: var(--text);
  padding: 0.2rem 0.35rem;
  border-radius: 4px;
}
.graph-node-list a:hover {
  background: var(--bg-hover);
  text-decoration: none;
}
/* Toast notification (centered bottom so it never covers the right inspector!) */
.toast {
  position: fixed;
  left: 50%;
  bottom: 2.35rem;
  transform: translateX(-50%);
  z-index: 80;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-md);
  color: var(--text-strong);
  padding: 0.55rem 0.95rem;
  border-radius: 8px;
  font-size: 0.84rem;
  display: none;
  align-items: center;
  gap: 0.65rem;
  max-width: min(460px, calc(100vw - 2rem));
}
.toast.open { display: flex; }
:root[data-theme="light"] .toast {
  background: #1d2029;
  color: #f4f5f7;
  border-color: rgba(15, 23, 42, 0.28);
  box-shadow: 0 10px 28px rgba(15, 23, 42, 0.22);
}

/* Login view */
.login-shell {
  min-height: 100dvh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1.5rem;
  background: var(--bg-primary);
}
.login-box {
  width: 100%;
  max-width: 350px;
  padding: 1.5rem;
  border-radius: 10px;
  background: var(--bg-secondary);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-md);
}

/* Responsive drawers & mobile ergonomics */
.mobile-only { display: none; }
.drawer-backdrop { display: none; }
.mobile-bar { display: none; }

@media (max-width: 1120px) {
  .workspace {
    grid-template-columns: 44px 240px minmax(0, 1fr);
  }
  .inspector {
    display: block !important;
    position: fixed;
    top: 0;
    right: 0;
    bottom: 0;
    width: min(85vw, 310px);
    z-index: 55;
    transform: translateX(104%);
    transition: transform 0.18s ease;
    box-shadow: var(--shadow-lg);
  }
  .inspector-head-mobile { display: flex; }
  body.inspector-open .inspector {
    transform: translateX(0);
  }
  body.inspector-open .drawer-backdrop {
    display: block;
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    z-index: 45;
  }
}

@media (max-width: 820px) {
  .workspace, .workspace.inspector-hidden {
    grid-template-columns: minmax(0, 1fr);
  }
  .ribbon { display: none; }
  .status-bar { display: none; }
  .mobile-only { display: inline-flex; }
  .hide-mobile { display: none !important; }

  /* Prevent iOS Safari input auto-zoom (must be >= 16px) */
  input, textarea, select, .editor-textarea, .md-editor-highlight, .filter-input, .inline-input, .switcher-input, .path-input {
    font-size: 16px !important;
  }
  .pane-bar {
    height: 48px;
    padding: 0 0.45rem;
    gap: 0.25rem;
  }
  .icon-btn {
    min-width: 36px;
    height: 36px;
    padding: 0 0.4rem;
  }
  .tb-btn {
    min-width: 35px;
    height: 40px;
    padding: 0 0.25rem;
  }
  .tb-sep {
    margin: 0 0.08rem;
  }
  .editor-toolbar {
    padding: 0.2rem 0.35rem;
    gap: 0.04rem;
  }
  .graph-node-panel { display: none; }
  .graph-controls {
    top: 0.5rem;
    left: 0.5rem;
    right: 0.5rem;
    max-width: calc(100% - 1rem);
    flex-wrap: nowrap;
  }
  .graph-controls input {
    flex: 1 1 140px;
    min-width: 0;
    width: auto !important;
  }
  .graph-zoom-btn {
    min-width: 36px;
    height: 36px;
  }
  .graph-hint { display: none; }
  .graph-legend {
    bottom: calc(64px + env(safe-area-inset-bottom, 0px));
    left: 0.5rem;
    right: 0.5rem;
    justify-content: center;
    gap: 0.2rem 0.34rem;
    padding: 0.28rem 0.36rem;
    font-size: 0.7rem;
  }
  .graph-legend .legend-dot {
    width: 6px;
    height: 6px;
    margin-right: 0.2rem;
  }
}

@media (max-width: 420px) {
  /* Compact single-row fit down to 360px (10 × 30px + Saved = 348px <= 360px with breathing room),
     with clean wrap at <= 340px (e.g. 320px) and zero horizontal scrolling or stray separators. */
  .editor-toolbar {
    flex-wrap: wrap;
    overflow-x: visible;
    row-gap: 0.12rem;
    gap: 0;
    padding: 0.18rem 0.35rem;
  }
  .editor-toolbar .tb-btn {
    min-width: 30px;
    height: 40px;
    padding: 0 0.08rem;
  }
  .editor-toolbar .tb-sep {
    display: none;
  }
  .editor-toolbar .save-status {
    font-size: 0.68rem;
    padding-left: 0.18rem;
  }
}

@media (max-width: 820px) {

  .explorer {
    position: fixed;
    top: 0;
    left: 0;
    bottom: 0;
    width: min(84vw, 310px);
    z-index: 55;
    transform: translateX(-104%);
    transition: transform 0.18s ease;
    box-shadow: var(--shadow-lg);
  }
  body.drawer-open .explorer {
    transform: translateX(0);
  }
  body.drawer-open .drawer-backdrop {
    display: block;
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    z-index: 45;
  }
  .canvas-scroll {
    padding: 1.2rem 1.05rem 5.5rem;
  }
  .md-editor-wrap {
    max-width: none;
  }
  .md-editor-highlight,
  .editor-textarea {
    padding: 1rem 1.05rem 6rem;
  }
  .editor-body.split {
    grid-template-columns: minmax(0, 1fr);
  }
  .editor-body.split .split-handle,
  .editor-body.split .preview-col {
    display: none;
  }
  .editor-body.mobile-preview .preview-col {
    display: block;
  }
  .doc-title { font-size: 1.6rem; }
  .mobile-bar {
    position: fixed;
    bottom: 0;
    left: 0;
    right: 0;
    z-index: 35;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    background: var(--bg-secondary);
    border-top: 1px solid var(--border);
    padding: 0.3rem 0.2rem env(safe-area-inset-bottom, 0.35rem);
    transform: translateY(var(--kb-offset));
  }
  .mobile-bar a, .mobile-bar button {
    border: none;
    background: transparent;
    color: var(--text-muted);
    font-size: 0.72rem;
    font-family: var(--font-sans);
    min-height: 44px;
    padding: 0.28rem 0.15rem;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.16rem;
    cursor: pointer;
    text-decoration: none;
  }
  .mobile-bar a.active, .mobile-bar a:hover, .mobile-bar button:hover {
    color: var(--accent);
  }
  .toast {
    left: 50%;
    right: auto;
    bottom: 4.5rem;
  }
}
"#;

pub const SW_JS: &str = r#"
const CACHE_NAME = 'bitop-notes-v24';
const STATIC_ASSETS = [
  '/assets/app.css',
  '/assets/app.js',
  '/assets/icon.svg',
  '/manifest.json'
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => cache.addAll(STATIC_ASSETS)).then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k)))
    ).then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const req = event.request;
  if (req.method !== 'GET') return;
  const url = new URL(req.url);
  if (url.origin !== self.location.origin) return;

  // Network-first with offline cache fallback so UI deploys take effect immediately
  // while keeping offline PWA assets available when disconnected.
  if (STATIC_ASSETS.includes(url.pathname)) {
    event.respondWith(
      fetch(req)
        .then((resp) => {
          if (resp && resp.ok) {
            const clone = resp.clone();
            caches.open(CACHE_NAME).then((c) => c.put(url.pathname, clone));
          }
          return resp;
        })
        .catch(() => caches.match(url.pathname).then((hit) => hit || caches.match(req)))
    );
    return;
  }

  // Network-first for HTML pages with clean CSP-safe offline fallback notice (no inline onclick!).
  if (req.headers.get('accept')?.includes('text/html')) {
    event.respondWith(
      fetch(req).catch(() =>
        new Response(
          '<!doctype html><html lang="en"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width,initial-scale=1"/><title>Offline — bitop-notes</title><link rel="stylesheet" href="/assets/app.css"/></head><body class="login-shell"><div class="login-box"><h1 style="margin:0 0 .5rem;font-size:1.2rem;color:var(--text-strong)">Offline</h1><p style="margin:0 0 1rem;color:var(--text-muted);font-size:.9rem">bitop-notes cannot reach the server right now. Any unsaved editor drafts are preserved in local storage and will recover safely when you reconnect.</p><a class="icon-btn primary" style="width:100%;height:38px;display:inline-flex;align-items:center;justify-content:center;text-decoration:none" href="">Retry</a></div></body></html>',
          { status: 503, headers: { 'Content-Type': 'text/html; charset=utf-8' } }
        )
      )
    );
  }
});
"#;

pub const APP_JS: &str = r#"
(() => {
  // Register PWA Service Worker for fast asset caching and clean offline fallback.
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch(() => {});
  }

  // Clear locally persisted note drafts on explicit logout so drafts don't linger on shared devices.
  document.querySelectorAll('form[action="/logout"]').forEach((form) => {
    form.addEventListener('submit', () => {
      try {
        for (let i = localStorage.length - 1; i >= 0; i--) {
          const k = localStorage.key(i);
          if (k && k.startsWith('bitop.drafts.')) {
            localStorage.removeItem(k);
          }
        }
      } catch (_) {}
    });
  });

  const isMac = /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent || '');
  const modLabel = isMac ? '⌘' : 'Ctrl+';
  document.querySelectorAll('[data-mod-key]').forEach((el) => {
    el.textContent = modLabel + (el.getAttribute('data-mod-key') || '');
  });

  // ---------- Toast helper (aria-live polite) ----------
  const toastEl = document.getElementById('toast');
  let toastTimer = null;
  function showToast(msg) {
    if (!toastEl) return;
    toastEl.textContent = msg;
    toastEl.classList.add('open');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toastEl.classList.remove('open'), 3200);
  }

  // ---------- Mobile VisualViewport Software Keyboard Adaptation ----------
  if (window.visualViewport) {
    const updateKb = () => {
      const diff = Math.max(0, window.innerHeight - window.visualViewport.height - window.visualViewport.offsetTop);
      document.documentElement.style.setProperty('--kb-offset', diff > 60 ? `${Math.round(diff)}px` : '0px');
    };
    window.visualViewport.addEventListener('resize', updateKb);
    window.visualViewport.addEventListener('scroll', updateKb);
  }

  // ---------- Manual Dark / Light Theme Toggle ----------
  const rootEl = document.documentElement;
  try {
    const savedTheme = localStorage.getItem('bitop.theme');
    if (savedTheme === 'light' || savedTheme === 'dark') {
      rootEl.setAttribute('data-theme', savedTheme);
    }
  } catch (_) {}

  document.querySelectorAll('[data-toggle-theme]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const current = rootEl.getAttribute('data-theme');
      const prefersLight = window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches;
      const effectiveLight = current ? current === 'light' : prefersLight;
      const next = effectiveLight ? 'dark' : 'light';
      rootEl.setAttribute('data-theme', next);
      try { localStorage.setItem('bitop.theme', next); } catch (_) {}
      showToast(next === 'dark' ? 'Dark theme enabled' : 'Light theme enabled');
    });
  });

  // ---------- Code Block Copy Buttons ----------
  document.addEventListener('click', (e) => {
    const btn = e.target.closest('.code-copy-btn');
    if (!btn) return;
    const block = btn.closest('.code-block');
    const code = block ? block.querySelector('code') : null;
    if (!code) return;
    const text = code.textContent || '';
    navigator.clipboard?.writeText(text).then(() => {
      const orig = btn.textContent;
      btn.textContent = 'Copied!';
      setTimeout(() => { btn.textContent = orig; }, 1600);
    }).catch(() => showToast('Copy failed'));
  });

  // ---------- Star / Bookmark Note Toggle ----------
  document.querySelectorAll('[data-toggle-star]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const path = btn.getAttribute('data-note-path');
      const isStarred = btn.getAttribute('data-starred') === '1';
      if (!path) return;
      btn.disabled = true;
      try {
        const resp = await fetch('/_/frontmatter', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ path, key: 'starred', value: isStarred ? '' : 'true' })
        });
        if (resp.ok) {
          window.location.reload();
        } else {
          const data = await resp.json().catch(() => ({}));
          showToast(data.error || 'Could not update star');
        }
      } catch (_) {
        showToast('Network error');
      } finally {
        btn.disabled = false;
      }
    });
  });

  // ---------- Template Chips on /new & Search Operator Chips on /search ----------
  document.querySelectorAll('[data-template-content]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const ta = document.getElementById('editor-content');
      if (!ta) return;
      const tpl = btn.getAttribute('data-template-content') || '';
      const folder = btn.getAttribute('data-template-folder');
      ta.value = tpl;
      ta.dispatchEvent(new Event('input'));
      const pathInp = document.getElementById('new-path');
      if (folder && pathInp && (!pathInp.value || pathInp.value.endsWith('/'))) {
        pathInp.value = folder + '/';
      }
      showToast('Template applied');
    });
  });

  document.querySelectorAll('[data-search-op]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const inp = document.getElementById('search-query-input');
      if (!inp) return;
      const op = btn.getAttribute('data-search-op') || '';
      inp.value = (inp.value ? inp.value.trimEnd() + ' ' : '') + op;
      inp.focus();
    });
  });

  // ---------- Local-Timezone Daily Note POST ----------
  function localIsoDate() {
    const d = new Date();
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  }

  document.querySelectorAll('[data-open-daily]').forEach((btn) => {
    btn.addEventListener('click', (e) => {
      e.preventDefault();
      const form = document.getElementById('daily-post-form');
      if (form) {
        const dateInp = form.querySelector('input[name="date"]');
        if (dateInp) dateInp.value = btn.getAttribute('data-daily-date') || localIsoDate();
        form.submit();
      }
    });
  });

  // ---------- Sidebar Folder Persistence + Scroll Restoration ----------
  const treeScroll = document.querySelector('.tree-scroll');
  const folderDetails = Array.from(document.querySelectorAll('.tree-folder[data-folder-path]'));
  try {
    const savedFolders = JSON.parse(localStorage.getItem('bitop.folders') || '{}');
    folderDetails.forEach((d) => {
      const p = d.getAttribute('data-folder-path');
      if (p && Object.prototype.hasOwnProperty.call(savedFolders, p)) {
        d.open = !!savedFolders[p];
      }
      d.addEventListener('toggle', () => {
        try {
          const map = JSON.parse(localStorage.getItem('bitop.folders') || '{}');
          map[p] = d.open;
          localStorage.setItem('bitop.folders', JSON.stringify(map));
        } catch (_) {}
      });
    });
    if (treeScroll) {
      const y = parseInt(localStorage.getItem('bitop.treeScroll') || '0', 10);
      if (y > 0) treeScroll.scrollTop = y;
      treeScroll.addEventListener('scroll', () => {
        try { localStorage.setItem('bitop.treeScroll', String(treeScroll.scrollTop)); } catch (_) {}
      }, { passive: true });
    }
  } catch (_) {}

  // ---------- Modals: Quick Switcher (Cmd+K), Quick Capture (Cmd+J), Rename, Delete ----------
  const switcher = document.getElementById('quick-switcher');
  const switcherInput = document.getElementById('switcher-input');
  const switcherList = document.getElementById('switcher-list');
  const captureModal = document.getElementById('quick-capture');
  const renameModal = document.getElementById('rename-modal');
  const deleteModal = document.getElementById('delete-modal');

  let notesIndex = null;
  let switcherSelected = 0;

  async function loadNotesIndex() {
    if (notesIndex !== null) return notesIndex;
    try {
      const resp = await fetch('/_/notes-index');
      notesIndex = resp.ok ? await resp.json() : [];
    } catch (_) {
      notesIndex = [];
    }
    return notesIndex;
  }

  function fuzzyScore(query, target) {
    if (!query) return 1;
    const q = query.toLowerCase();
    const t = target.toLowerCase();
    const exact = t.indexOf(q);
    if (exact >= 0) return 1000 - exact;
    let qi = 0;
    let score = 0;
    for (let i = 0; i < t.length && qi < q.length; i++) {
      if (t[i] === q[qi]) {
        score += 10;
        qi++;
      }
    }
    return qi === q.length ? score : 0;
  }

  async function renderSwitcher(raw) {
    if (!switcherList) return;
    const list = await loadNotesIndex();
    const q = raw.trim();
    const scored = list
      .map((n) => {
        const aliasScore = (n.aliases || []).reduce((best, a) => Math.max(best, fuzzyScore(q, a) * 1.8), 0);
        return {
          note: n,
          score: Math.max(fuzzyScore(q, n.title) * 2, aliasScore, fuzzyScore(q, n.path))
        };
      })
      .filter((x) => !q || x.score > 0)
      .sort((a, b) => b.score - a.score)
      .slice(0, 30);

    switcherSelected = 0;
    switcherList.innerHTML = '';

    scored.forEach((item, idx) => {
      const li = document.createElement('li');
      if (idx === 0) li.className = 'selected';
      const a = document.createElement('a');
      a.href = '/note?path=' + encodeURIComponent(item.note.path);
      const tSpan = document.createElement('span');
      tSpan.textContent = item.note.title;
      const pSpan = document.createElement('span');
      pSpan.className = 'mono';
      pSpan.style.fontSize = '0.74rem';
      pSpan.style.color = 'var(--text-muted)';
      pSpan.textContent = item.note.path;
      a.appendChild(tSpan);
      a.appendChild(pSpan);
      li.appendChild(a);
      switcherList.appendChild(li);
    });

    if (q) {
      const li = document.createElement('li');
      if (scored.length === 0) li.className = 'selected';
      const a = document.createElement('a');
      a.href = '/new?path=' + encodeURIComponent('00-inbox/' + q.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') + '.md');
      const tSpan = document.createElement('span');
      tSpan.textContent = `Create new note "${q}"`;
      const pSpan = document.createElement('span');
      pSpan.style.fontSize = '0.74rem';
      pSpan.style.color = 'var(--accent)';
      pSpan.textContent = '00-inbox';
      a.appendChild(tSpan);
      a.appendChild(pSpan);
      li.appendChild(a);
      switcherList.appendChild(li);
    }
  }

  function openSwitcher() {
    if (!switcher) return;
    switcher.showModal();
    if (switcherInput) {
      switcherInput.value = '';
      renderSwitcher('');
      switcherInput.focus();
    }
  }

  function openCapture() {
    if (!captureModal) return;
    captureModal.showModal();
    const inp = captureModal.querySelector('input[name="title"]');
    if (inp) inp.focus();
  }

  function openRename() {
    if (!renameModal) return;
    renameModal.showModal();
    const inp = renameModal.querySelector('input[name="new_path"]');
    if (inp) { inp.focus(); inp.select(); }
  }

  function openDeleteConfirm() {
    if (!deleteModal) return;
    deleteModal.showModal();
  }

  if (switcherInput) {
    switcherInput.addEventListener('input', (e) => renderSwitcher(e.target.value));
    switcherInput.addEventListener('keydown', (e) => {
      const items = switcherList ? Array.from(switcherList.querySelectorAll('li')) : [];
      if (e.key === 'ArrowDown' && items.length) {
        e.preventDefault();
        switcherSelected = (switcherSelected + 1) % items.length;
        items.forEach((li, i) => li.classList.toggle('selected', i === switcherSelected));
      } else if (e.key === 'ArrowUp' && items.length) {
        e.preventDefault();
        switcherSelected = (switcherSelected - 1 + items.length) % items.length;
        items.forEach((li, i) => li.classList.toggle('selected', i === switcherSelected));
      } else if (e.key === 'Enter') {
        const q = switcherInput.value.trim();
        if (e.shiftKey && q) {
          e.preventDefault();
          window.location.href = '/search?q=' + encodeURIComponent(q);
          return;
        }
        const active = items[switcherSelected];
        const link = active ? active.querySelector('a') : null;
        if (link) {
          e.preventDefault();
          window.location.href = link.href;
        } else if (q) {
          e.preventDefault();
          window.location.href = '/search?q=' + encodeURIComponent(q);
        }
      }
    });
  }

  [switcher, captureModal, renameModal, deleteModal].forEach((dlg) => {
    if (!dlg) return;
    dlg.addEventListener('click', (e) => { if (e.target === dlg) dlg.close(); });
  });

  document.querySelectorAll('[data-open-switcher]').forEach((el) =>
    el.addEventListener('click', (e) => { e.preventDefault(); openSwitcher(); })
  );
  document.querySelectorAll('[data-open-capture]').forEach((el) =>
    el.addEventListener('click', (e) => { e.preventDefault(); openCapture(); })
  );
  document.querySelectorAll('[data-open-rename]').forEach((el) =>
    el.addEventListener('click', (e) => { e.preventDefault(); openRename(); })
  );
  document.querySelectorAll('[data-open-delete]').forEach((el) =>
    el.addEventListener('click', (e) => { e.preventDefault(); openDeleteConfirm(); })
  );
  document.querySelectorAll('[data-close-modal]').forEach((el) =>
    el.addEventListener('click', () => {
      const dlg = el.closest('dialog');
      if (dlg) dlg.close();
    })
  );

  const folderPick = document.getElementById('rename-folder-pick');
  const renamePathInput = document.getElementById('new-path-rename');
  if (folderPick && renamePathInput) {
    folderPick.addEventListener('change', () => {
      const dir = folderPick.value;
      const file = renamePathInput.value.split('/').pop() || 'note.md';
      renamePathInput.value = dir ? `${dir}/${file}` : file;
    });
  }

  // ---------- Accessible Drawers (inert + focus management) ----------
  const workspace = document.querySelector('.workspace');
  const explorerAside = document.querySelector('aside.explorer');
  const inspectorAside = document.querySelector('aside.inspector');
  let lastDrawerTrigger = null;

  function syncDrawerInert() {
    const narrow = window.innerWidth <= 820;
    const medium = window.innerWidth <= 1120;
    if (explorerAside) {
      const hidden = narrow && !document.body.classList.contains('drawer-open');
      explorerAside.inert = hidden;
      explorerAside.setAttribute('aria-hidden', hidden ? 'true' : 'false');
    }
    if (inspectorAside) {
      const hidden = medium && !document.body.classList.contains('inspector-open');
      inspectorAside.inert = hidden;
      inspectorAside.setAttribute('aria-hidden', hidden ? 'true' : 'false');
    }
  }
  syncDrawerInert();
  window.addEventListener('resize', syncDrawerInert);

  function closeMobileDrawers() {
    const wasOpen = document.body.classList.contains('drawer-open') || document.body.classList.contains('inspector-open');
    document.body.classList.remove('drawer-open');
    document.body.classList.remove('inspector-open');
    syncDrawerInert();
    if (wasOpen && lastDrawerTrigger) {
      lastDrawerTrigger.focus();
      lastDrawerTrigger = null;
    }
  }

  function toggleInspector(trigger) {
    if (window.innerWidth <= 1120) {
      document.body.classList.remove('drawer-open');
      const next = !document.body.classList.contains('inspector-open');
      document.body.classList.toggle('inspector-open', next);
      syncDrawerInert();
      if (next) {
        lastDrawerTrigger = trigger || document.activeElement;
        inspectorAside?.querySelector('button, a')?.focus();
      } else if (lastDrawerTrigger) {
        lastDrawerTrigger.focus();
        lastDrawerTrigger = null;
      }
      return;
    }
    if (!workspace) return;
    workspace.classList.toggle('inspector-hidden');
    try {
      localStorage.setItem('bitop.inspectorHidden', workspace.classList.contains('inspector-hidden') ? '1' : '0');
    } catch (_) {}
  }

  document.querySelectorAll('[data-toggle-inspector]').forEach((btn) =>
    btn.addEventListener('click', (e) => { e.preventDefault(); toggleInspector(btn); })
  );
  document.querySelectorAll('[data-close-inspector]').forEach((btn) =>
    btn.addEventListener('click', () => closeMobileDrawers())
  );
  try {
    if (workspace && window.innerWidth > 1120 && localStorage.getItem('bitop.inspectorHidden') === '1') {
      workspace.classList.add('inspector-hidden');
    }
  } catch (_) {}

  document.querySelectorAll('[data-toggle-drawer]').forEach((btn) => {
    btn.addEventListener('click', (e) => {
      e.preventDefault();
      document.body.classList.remove('inspector-open');
      const next = !document.body.classList.contains('drawer-open');
      document.body.classList.toggle('drawer-open', next);
      syncDrawerInert();
      if (next) {
        lastDrawerTrigger = btn;
        explorerAside?.querySelector('input, a, button')?.focus();
      } else if (lastDrawerTrigger) {
        lastDrawerTrigger.focus();
        lastDrawerTrigger = null;
      }
    });
  });
  const backdrop = document.getElementById('drawer-backdrop');
  if (backdrop) backdrop.addEventListener('click', closeMobileDrawers);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && (document.body.classList.contains('drawer-open') || document.body.classList.contains('inspector-open'))) {
      closeMobileDrawers();
    }
  });

  // ---------- Live Sidebar File Filter ----------
  const treeFilter = document.getElementById('tree-filter');
  if (treeFilter) {
    const fileItems = Array.from(document.querySelectorAll('[data-tree-file]'));
    const folders = Array.from(document.querySelectorAll('.tree-folder'));
    treeFilter.addEventListener('input', (e) => {
      const q = e.target.value.trim().toLowerCase();
      for (const li of fileItems) {
        const hay = (li.getAttribute('data-tree-file') || '').toLowerCase();
        li.style.display = !q || hay.includes(q) ? '' : 'none';
      }
      if (q) folders.forEach((d) => { d.open = true; });
    });
  }

  // ---------- Interactive Task Checkboxes (AST exact line numbers) ----------
  const readerRoot = document.querySelector('[data-reader-path]');
  if (readerRoot) {
    let currentRev = readerRoot.getAttribute('data-reader-rev') || '';
    const notePath = readerRoot.getAttribute('data-reader-path');

    readerRoot.querySelectorAll('input.task-toggle').forEach((cb) => {
      cb.addEventListener('change', async () => {
        const line = parseInt(cb.getAttribute('data-task-line') || '0', 10);
        cb.disabled = true;
        try {
          const resp = await fetch('/_/toggle-task', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ path: notePath, line, expected_revision: currentRev })
          });
          const data = await resp.json().catch(() => ({}));
          if (!resp.ok) {
            cb.checked = !cb.checked;
            showToast(data.error || 'Could not update checkbox — reload note');
          } else if (data.revision) {
            currentRev = data.revision;
            readerRoot.setAttribute('data-reader-rev', currentRev);
          }
        } catch (_) {
          cb.checked = !cb.checked;
          showToast('Network error saving task');
        } finally {
          cb.disabled = false;
        }
      });
    });
  }

  // ---------- Inline Frontmatter Property Editing ----------
  const propForm = document.getElementById('prop-add-form');
  if (propForm) {
    propForm.addEventListener('submit', async (e) => {
      e.preventDefault();
      const notePath = propForm.getAttribute('data-note-path');
      const key = propForm.querySelector('input[name="key"]').value.trim();
      const val = propForm.querySelector('input[name="value"]').value.trim();
      if (!key) return;
      const resp = await fetch('/_/frontmatter', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ path: notePath, key, value: val })
      });
      if (resp.ok) {
        window.location.reload();
      } else {
        const data = await resp.json().catch(() => ({}));
        showToast(data.error || 'Failed to update property');
      }
    });
  }

  // ---------- Obsidian-Grade Editor: Live Highlighting, Hidden YAML, Revision-Safe Drafts, LCS Diff ----------
  const editorForm = document.getElementById('editor-form');
  const textarea = document.getElementById('editor-content');
  const highlightEl = document.getElementById('editor-highlight');
  const fmHiddenInput = document.getElementById('editor-frontmatter');
  const toggleYamlBtn = document.getElementById('toggle-yaml');
  const saveStatus = document.getElementById('save-status');
  const revInput = editorForm ? editorForm.querySelector('input[name="expected_revision"]') : null;
  const pathInput = editorForm ? editorForm.querySelector('input[name="path"]') : null;
  const editorBody = document.getElementById('editor-body');
  const previewPane = document.getElementById('live-preview');
  const splitBtn = document.getElementById('toggle-split');
  const mobilePreviewBtn = document.getElementById('toggle-mobile-preview');
  const mobileEditBtn = document.getElementById('toggle-mobile-edit');
  const splitHandle = document.getElementById('split-handle');
  const wikiSuggest = document.getElementById('wiki-suggest');
  const wordCountEl = document.getElementById('status-words');
  const conflictBar = document.getElementById('conflict-bar');
  const conflictDiffEl = document.getElementById('conflict-diff');
  const draftBar = document.getElementById('draft-bar');
  const imgFileInput = document.getElementById('img-upload-input');

  const isAjaxEditor = !!(editorForm && editorForm.getAttribute('data-ajax-save') === '1');
  const draftKey = pathInput ? 'bitop.drafts.v3:' + pathInput.value : null;
  const tabId = (window.crypto && crypto.randomUUID)
    ? crypto.randomUUID()
    : ('t-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 8));

  let showingYaml = false;
  let editSeq = 0;
  let savedSeq = 0;
  let inFlightPromise = null;
  let queuedSave = false;
  let autosaveTimer = null;
  let previewTimer = null;
  let previewSeq = 0;
  let previewAbort = null;
  let suggestSelected = 0;
  let latestServerContent = null;
  let latestServerRev = null;

  function splitFrontmatterPrefix(raw) {
    const m = raw.match(/^(---\r?\n[\s\S]*?\r?\n(?:---|\.\.\.)(?:\r?\n|$))/);
    if (!m) return { prefix: '', body: raw };
    return { prefix: m[1], body: raw.slice(m[1].length) };
  }

  function getFullDocumentText() {
    if (!textarea) return '';
    if (showingYaml || !fmHiddenInput || !fmHiddenInput.value) return textarea.value;
    return fmHiddenInput.value + textarea.value;
  }

  function setFullDocumentText(fullText) {
    if (!textarea) return;
    if (showingYaml || !fmHiddenInput) {
      textarea.value = fullText;
    } else {
      const split = splitFrontmatterPrefix(fullText);
      fmHiddenInput.value = split.prefix;
      textarea.value = split.body;
    }
    syncEditorHighlight();
    updateWordCount();
  }

  // Toggle showing raw YAML frontmatter inside the editor
  if (toggleYamlBtn && textarea && fmHiddenInput) {
    toggleYamlBtn.addEventListener('click', () => {
      if (!showingYaml) {
        const prefix = fmHiddenInput.value || '';
        textarea.value = prefix + textarea.value;
        fmHiddenInput.value = '';
        showingYaml = true;
        toggleYamlBtn.classList.add('active');
        toggleYamlBtn.setAttribute('aria-pressed', 'true');
      } else {
        const split = splitFrontmatterPrefix(textarea.value);
        fmHiddenInput.value = split.prefix;
        textarea.value = split.body;
        showingYaml = false;
        toggleYamlBtn.classList.remove('active');
        toggleYamlBtn.setAttribute('aria-pressed', 'false');
      }
      syncEditorHighlight();
    });
  }

  // Zero-drift live Obsidian Markdown syntax highlighter
  function escHtml(s) {
    return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  }

  function highlightInlineMd(escapedLine) {
    let out = escapedLine;
    // Inline code
    out = out.replace(/(`[^`\n]+`)/g, '<span class="md-code">$1</span>');
    // Wikilinks & embeds
    out = out.replace(/(!?\[\[)([^\[\]\n]+)(\]\])/g, '<span class="md-syntax">$1</span><span class="md-wiki">$2</span><span class="md-syntax">$3</span>');
    // Highlights ==text==
    out = out.replace(/(==)([^=\n]+)(==)/g, '<span class="md-syntax">$1</span><span class="md-mark">$2</span><span class="md-syntax">$3</span>');
    // Bold **text**
    out = out.replace(/(\*\*)([^*\n]+)(\*\*)/g, '<span class="md-syntax">$1</span><span class="md-bold">$2</span><span class="md-syntax">$3</span>');
    // Italic *text*
    out = out.replace(/(^|[^*])(\*)([^*\n]+)(\*)(?!\*)/g, '$1<span class="md-syntax">$2</span><span class="md-em">$3</span><span class="md-syntax">$4</span>');
    // Inline #tags
    out = out.replace(/(^|[\s,(])(#[A-Za-z][A-Za-z0-9_/-]*)/g, '$1<span class="md-tag">$2</span>');
    return out;
  }

  function renderHighlightedMarkdown(src) {
    const lines = src.split('\n');
    let inFence = false;
    let inFm = false;
    const htmlLines = lines.map((rawLine, idx) => {
      const esc = escHtml(rawLine);
      if (idx === 0 && rawLine.trim() === '---') {
        inFm = true;
        return `<span class="md-syntax">${esc}</span>`;
      }
      if (inFm) {
        if (rawLine.trim() === '---' || rawLine.trim() === '...') {
          inFm = false;
          return `<span class="md-syntax">${esc}</span>`;
        }
        return esc.replace(/^([A-Za-z0-9_-]+)(:)/, '<span class="md-fm-key">$1</span><span class="md-syntax">$2</span>');
      }
      if (/^\s*(?:```|~~~)/.test(rawLine)) {
        inFence = !inFence;
        return `<span class="md-fence">${esc}</span>`;
      }
      if (inFence) {
        return `<span class="md-code">${esc}</span>`;
      }
      const hMatch = esc.match(/^(#{1,6})(\s+)(.*)$/);
      if (hMatch) {
        const lvl = hMatch[1].length;
        const cls = lvl === 1 ? 'md-h1' : (lvl === 2 ? 'md-h2' : 'md-h3');
        return `<span class="md-syntax">${hMatch[1]}${hMatch[2]}</span><span class="${cls}">${highlightInlineMd(hMatch[3])}</span>`;
      }
      if (/^\s*&gt;/.test(esc)) {
        return `<span class="md-quote">${highlightInlineMd(esc)}</span>`;
      }
      const taskMatch = esc.match(/^(\s*(?:[-*+]|\d+\.)\s+)(\[[ xX]\])(.*)$/);
      if (taskMatch) {
        return `<span class="md-syntax">${taskMatch[1]}</span><span class="md-task">${taskMatch[2]}</span>${highlightInlineMd(taskMatch[3])}`;
      }
      const listMatch = esc.match(/^(\s*(?:[-*+]|\d+\.)\s+)(.*)$/);
      if (listMatch) {
        return `<span class="md-syntax">${listMatch[1]}</span>${highlightInlineMd(listMatch[2])}`;
      }
      return highlightInlineMd(esc);
    });
    return htmlLines.join('\n') + '\n';
  }

  function syncEditorHighlight() {
    if (!textarea || !highlightEl) return;
    highlightEl.innerHTML = renderHighlightedMarkdown(textarea.value);
    highlightEl.scrollTop = textarea.scrollTop;
    highlightEl.scrollLeft = textarea.scrollLeft;
  }

  function setStatus(text, cls) {
    if (!saveStatus) return;
    saveStatus.textContent = text;
    saveStatus.className = 'save-status ' + (cls || '');
  }

  function updateWordCount() {
    if (!textarea || !wordCountEl) return;
    const bodyOnly = splitFrontmatterPrefix(getFullDocumentText()).body;
    const words = bodyOnly.trim() ? bodyOnly.trim().split(/\s+/).length : 0;
    const mins = Math.max(1, Math.floor(words / 220));
    wordCountEl.textContent = `${words} words · ${mins} min read`;
  }

  function isPreviewVisible() {
    if (!editorBody || !previewPane) return false;
    if (window.innerWidth <= 820) return editorBody.classList.contains('mobile-preview');
    return editorBody.classList.contains('split');
  }

  // Restore saved Split preference & auto-collapse right inspector on medium screens
  if (editorBody && splitBtn) {
    try {
      const pref = localStorage.getItem('bitop.splitMode');
      const useSplit = pref === null ? window.innerWidth >= 1200 : pref === '1';
      editorBody.classList.toggle('split', useSplit);
      splitBtn.classList.toggle('active', useSplit);
      splitBtn.setAttribute('aria-pressed', useSplit ? 'true' : 'false');
      if (useSplit && workspace && window.innerWidth > 1120 && window.innerWidth < 1480) {
        workspace.classList.add('inspector-hidden');
      }
      const ratio = localStorage.getItem('bitop.splitRatio');
      if (ratio) editorBody.style.setProperty('--split-ratio', ratio);
    } catch (_) {}

    splitBtn.addEventListener('click', () => {
      const next = !editorBody.classList.contains('split');
      editorBody.classList.toggle('split', next);
      splitBtn.classList.toggle('active', next);
      splitBtn.setAttribute('aria-pressed', next ? 'true' : 'false');
      try { localStorage.setItem('bitop.splitMode', next ? '1' : '0'); } catch (_) {}
      if (next && workspace && window.innerWidth > 1120 && window.innerWidth < 1480) {
        workspace.classList.add('inspector-hidden');
      }
      if (next) refreshPreview();
    });
  }

  // Single clean segmented Edit | Preview toggle on mobile
  function setMobilePreview(showPreview) {
    if (!editorBody) return;
    editorBody.classList.toggle('mobile-preview', showPreview);
    mobilePreviewBtn?.classList.toggle('active', showPreview);
    mobilePreviewBtn?.setAttribute('aria-pressed', showPreview ? 'true' : 'false');
    mobileEditBtn?.classList.toggle('active', !showPreview);
    mobileEditBtn?.setAttribute('aria-pressed', showPreview ? 'false' : 'true');
    if (showPreview) refreshPreview();
  }
  mobilePreviewBtn?.addEventListener('click', () => setMobilePreview(true));
  mobileEditBtn?.addEventListener('click', () => setMobilePreview(false));

  // Pointer AND keyboard-accessible split handle
  function setSplitPct(pct) {
    if (!editorBody) return;
    const clamped = Math.min(72, Math.max(28, pct));
    const val = clamped.toFixed(1) + '%';
    editorBody.style.setProperty('--split-ratio', val);
    splitHandle?.setAttribute('aria-valuenow', String(Math.round(clamped)));
    try { localStorage.setItem('bitop.splitRatio', val); } catch (_) {}
  }

  if (splitHandle && editorBody) {
    splitHandle.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      splitHandle.classList.add('dragging');
      const rect = editorBody.getBoundingClientRect();
      function onMove(ev) {
        setSplitPct(((ev.clientX - rect.left) / rect.width) * 100);
      }
      function onUp() {
        splitHandle.classList.remove('dragging');
        window.removeEventListener('pointermove', onMove);
        window.removeEventListener('pointerup', onUp);
      }
      window.addEventListener('pointermove', onMove);
      window.addEventListener('pointerup', onUp);
    });
    splitHandle.addEventListener('keydown', (e) => {
      const curr = parseFloat(getComputedStyle(editorBody).getPropertyValue('--split-ratio')) || 50;
      if (e.key === 'ArrowLeft') { e.preventDefault(); setSplitPct(curr - 4); }
      else if (e.key === 'ArrowRight') { e.preventDefault(); setSplitPct(curr + 4); }
      else if (e.key === 'Home') { e.preventDefault(); setSplitPct(50); }
    });
  }

  // Real LCS line diff for accurate conflict comparison
  function renderLcsDiff(container, theirs, mine) {
    const a = (theirs || '').split('\n');
    const b = (mine || '').split('\n');
    const n = a.length;
    const m = b.length;
    container.innerHTML = '';

    // Cap DP table for very large notes (> 800 lines) with prefix/suffix trim
    let start = 0;
    while (start < n && start < m && a[start] === b[start]) start++;
    let endA = n - 1;
    let endB = m - 1;
    while (endA >= start && endB >= start && a[endA] === b[endB]) { endA--; endB--; }

    const midA = a.slice(start, endA + 1);
    const midB = b.slice(start, endB + 1);
    const rows = [];

    for (let i = Math.max(0, start - 2); i < start; i++) {
      rows.push({ kind: 'ctx', text: '  ' + a[i] });
    }

    if (midA.length * midB.length <= 250000) {
      const la = midA.length;
      const lb = midB.length;
      const dp = Array.from({ length: la + 1 }, () => new Uint32Array(lb + 1));
      for (let i = la - 1; i >= 0; i--) {
        for (let j = lb - 1; j >= 0; j--) {
          dp[i][j] = midA[i] === midB[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
        }
      }
      let i = 0, j = 0;
      while (i < la || j < lb) {
        if (i < la && j < lb && midA[i] === midB[j]) {
          rows.push({ kind: 'ctx', text: '  ' + midA[i] });
          i++; j++;
        } else if (j < lb && (i === la || dp[i][j + 1] >= dp[i + 1][j])) {
          rows.push({ kind: 'add', text: '+ [yours]  ' + midB[j] });
          j++;
        } else {
          rows.push({ kind: 'del', text: '- [server] ' + midA[i] });
          i++;
        }
      }
    } else {
      midA.forEach((l) => rows.push({ kind: 'del', text: '- [server] ' + l }));
      midB.forEach((l) => rows.push({ kind: 'add', text: '+ [yours]  ' + l }));
    }

    for (let i = endA + 1; i < Math.min(n, endA + 3); i++) {
      rows.push({ kind: 'ctx', text: '  ' + a[i] });
    }

    rows.forEach((r) => {
      const span = document.createElement('span');
      span.className = r.kind === 'add' ? 'diff-add' : (r.kind === 'del' ? 'diff-del' : 'diff-ctx');
      span.textContent = r.text;
      container.appendChild(span);
    });
  }

  // Per-tab draft map keyed by tabId so concurrent tabs NEVER erase each other's unsaved drafts!
  function loadDraftMap() {
    if (!draftKey) return {};
    try {
      const raw = localStorage.getItem(draftKey);
      if (!raw) return {};
      const parsed = JSON.parse(raw);
      return (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) ? parsed : {};
    } catch (_) {
      return {};
    }
  }

  function saveDraftMap(map) {
    if (!draftKey) return;
    try {
      const keys = Object.keys(map);
      if (keys.length === 0) localStorage.removeItem(draftKey);
      else localStorage.setItem(draftKey, JSON.stringify(map));
    } catch (_) {}
  }

  function writeLocalDraft() {
    if (!draftKey || !textarea) return;
    const map = loadDraftMap();
    map[tabId] = {
      content: getFullDocumentText(),
      baseRevision: revInput ? revInput.value : '',
      savedAt: Date.now()
    };
    saveDraftMap(map);
  }

  function readNewestDraft() {
    const map = loadDraftMap();
    let newest = null;
    for (const [id, entry] of Object.entries(map)) {
      if (entry && typeof entry.content === 'string') {
        if (!newest || (entry.savedAt || 0) > (newest.savedAt || 0)) {
          newest = { id, ...entry };
        }
      }
    }
    return newest;
  }

  function clearLocalDraft(specificId = tabId) {
    if (!draftKey) return;
    const map = loadDraftMap();
    if (Object.prototype.hasOwnProperty.call(map, specificId)) {
      delete map[specificId];
      saveDraftMap(map);
    }
  }

  // Detect competing draft updates from another browser tab without discarding either tab's draft
  window.addEventListener('storage', (e) => {
    if (draftKey && e.key === draftKey && e.newValue) {
      showToast('Another tab also has an active draft for this note');
    }
  });

  async function saveInPlace(overrideExpectedRev = null) {
    if (!isAjaxEditor || !textarea || !pathInput) return true;
    if (inFlightPromise) {
      queuedSave = true;
      await inFlightPromise;
      if (editSeq <= savedSeq && overrideExpectedRev === null) return true;
    }

    const run = async () => {
      const seqToSave = editSeq;
      const snapshot = getFullDocumentText();
      const revToSend = overrideExpectedRev !== null ? overrideExpectedRev : (revInput ? revInput.value : null);
      setStatus('Saving…', '');

      try {
        const resp = await fetch('/_/save', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            path: pathInput.value,
            content: snapshot,
            expected_revision: revToSend
          })
        });
        const data = await resp.json().catch(() => ({}));
        if (resp.status === 409) {
          latestServerContent = data.server_content ?? null;
          latestServerRev = data.server_revision ?? null;
          setStatus('Conflict — note changed externally', 'error');
          if (conflictBar) conflictBar.classList.add('open');
          return false;
        }
        if (!resp.ok) {
          setStatus(data.error || 'Save failed', 'error');
          return false;
        }
        if (revInput && data.revision) revInput.value = data.revision;
        if (conflictBar) conflictBar.classList.remove('open');
        if (conflictDiffEl) conflictDiffEl.classList.remove('open');
        if (seqToSave === editSeq && getFullDocumentText() === snapshot) {
          savedSeq = seqToSave;
          setStatus('Saved', 'saved');
          clearLocalDraft();
        } else {
          setStatus('Unsaved changes', 'dirty');
          queuedSave = true;
        }
        return true;
      } catch (_) {
        setStatus('Offline — draft saved locally', 'error');
        return false;
      }
    };

    const p = run();
    inFlightPromise = p;
    const result = await p;
    inFlightPromise = null;

    if (queuedSave && editSeq > savedSeq) {
      queuedSave = false;
      return saveInPlace(null);
    }
    return result;
  }

  async function flushBeforeNavigate() {
    clearTimeout(autosaveTimer);
    if (inFlightPromise) {
      await inFlightPromise;
    }
    if (editSeq > savedSeq) {
      return saveInPlace(null);
    }
    return true;
  }

  // Conflict resolution buttons (Overwrite sends exact latestServerRev — NEVER null!)
  document.getElementById('conflict-reload')?.addEventListener('click', () => {
    if (latestServerContent !== null && textarea) {
      setFullDocumentText(latestServerContent);
      if (revInput && latestServerRev) revInput.value = latestServerRev;
      savedSeq = ++editSeq;
      clearLocalDraft();
      conflictBar?.classList.remove('open');
      conflictDiffEl?.classList.remove('open');
      setStatus('Reloaded latest version', 'saved');
      refreshPreview();
    } else {
      window.location.reload();
    }
  });
  document.getElementById('conflict-overwrite')?.addEventListener('click', () => {
    // Submit against the EXACT server revision shown in the conflict diff!
    if (latestServerRev) {
      saveInPlace(latestServerRev);
    } else {
      showToast('Reload note to obtain latest server revision');
    }
  });
  document.getElementById('conflict-show-diff')?.addEventListener('click', () => {
    if (!conflictDiffEl || !textarea) return;
    renderLcsDiff(conflictDiffEl, latestServerContent || '', getFullDocumentText());
    conflictDiffEl.classList.toggle('open');
  });

  // Revision-safe Local Draft Recovery on editor load (preserves other tabs' drafts!)
  if (isAjaxEditor && draftKey && textarea && draftBar) {
    const savedDraft = readNewestDraft();
    const initialFull = getFullDocumentText();
    if (savedDraft && savedDraft.content !== initialFull) {
      draftBar.classList.add('open');
      document.getElementById('draft-restore')?.addEventListener('click', () => {
        setFullDocumentText(savedDraft.content);
        if (revInput && savedDraft.baseRevision) {
          revInput.value = savedDraft.baseRevision;
        }
        editSeq++;
        clearLocalDraft(savedDraft.id);
        writeLocalDraft();
        draftBar.classList.remove('open');
        setStatus('Draft restored — checking revision…', 'dirty');
        saveInPlace(null);
      });
      document.getElementById('draft-discard')?.addEventListener('click', () => {
        clearLocalDraft(savedDraft.id);
        draftBar.classList.remove('open');
      });
    }
  }

  // Latest-response-wins Split Preview
  async function refreshPreview() {
    if (!textarea || !previewPane || !isPreviewVisible()) return;
    const reqSeq = ++previewSeq;
    if (previewAbort) previewAbort.abort();
    previewAbort = new AbortController();
    try {
      const resp = await fetch('/_/preview', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        signal: previewAbort.signal,
        body: JSON.stringify({
          path: pathInput ? pathInput.value : 'draft.md',
          content: getFullDocumentText()
        })
      });
      if (resp.ok && reqSeq === previewSeq) {
        const data = await resp.json();
        previewPane.innerHTML = data.html || '';
      }
    } catch (_) {}
  }

  // Scroll sync between editor, syntax highlight overlay, and split preview
  if (textarea) {
    textarea.addEventListener('scroll', () => {
      if (highlightEl) {
        highlightEl.scrollTop = textarea.scrollTop;
        highlightEl.scrollLeft = textarea.scrollLeft;
      }
      if (previewPane && isPreviewVisible()) {
        const maxEd = textarea.scrollHeight - textarea.clientHeight;
        const maxPr = previewPane.scrollHeight - previewPane.clientHeight;
        if (maxEd > 0 && maxPr > 0) {
          previewPane.scrollTop = (textarea.scrollTop / maxEd) * maxPr;
        }
      }
    }, { passive: true });
  }

  // Source-aware Outline heading click in Edit mode
  if (textarea) {
    document.querySelectorAll('[data-heading-line]').forEach((link) => {
      link.addEventListener('click', (e) => {
        const fileLine = parseInt(link.getAttribute('data-heading-line') || '0', 10);
        if (!fileLine) return;
        e.preventDefault();
        const fmLines = (!showingYaml && fmHiddenInput && fmHiddenInput.value)
          ? fmHiddenInput.value.split('\n').length - 1
          : 0;
        const line = Math.max(1, fileLine - fmLines);
        const lines = textarea.value.split('\n');
        let offset = 0;
        for (let i = 0; i < Math.min(line - 1, lines.length); i++) {
          offset += lines[i].length + 1;
        }
        textarea.focus();
        textarea.setSelectionRange(offset, offset);
        const ratio = (line - 1) / Math.max(1, lines.length);
        textarea.scrollTop = Math.max(0, ratio * textarea.scrollHeight - 80);
        if (highlightEl) highlightEl.scrollTop = textarea.scrollTop;
        closeMobileDrawers();
      });
    });
  }

  // Undo-safe text insertion helper
  function insertUndoable(text, selStart, selEnd, selectInnerOffset, selectInnerLen) {
    if (!textarea) return;
    textarea.focus();
    textarea.setSelectionRange(selStart, selEnd);
    let ok = false;
    try {
      ok = document.execCommand('insertText', false, text);
    } catch (_) {}
    if (!ok) {
      textarea.setRangeText(text, selStart, selEnd, 'end');
    }
    if (typeof selectInnerOffset === 'number') {
      textarea.setSelectionRange(selStart + selectInnerOffset, selStart + selectInnerOffset + selectInnerLen);
    }
    textarea.dispatchEvent(new Event('input'));
  }

  function wrapSelection(before, after, placeholder) {
    if (!textarea) return;
    const s = textarea.selectionStart;
    const e = textarea.selectionEnd;
    const sel = textarea.value.slice(s, e) || placeholder || '';
    insertUndoable(before + sel + after, s, e, before.length, sel.length);
  }

  function toggleLinePrefix(prefix) {
    if (!textarea) return;
    const s = textarea.selectionStart;
    const lineStart = textarea.value.lastIndexOf('\n', s - 1) + 1;
    const lineEndIdx = textarea.value.indexOf('\n', s);
    const lineEnd = lineEndIdx === -1 ? textarea.value.length : lineEndIdx;
    const line = textarea.value.slice(lineStart, lineEnd);
    if (line.startsWith(prefix)) {
      insertUndoable(line.slice(prefix.length), lineStart, lineEnd);
    } else if (prefix === '## ' && /^#{1,6}\s+/.test(line)) {
      insertUndoable(line.replace(/^#{1,6}\s+/, prefix), lineStart, lineEnd);
    } else {
      insertUndoable(prefix + line, lineStart, lineEnd);
    }
  }

  document.querySelectorAll('[data-fmt]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const fmt = btn.getAttribute('data-fmt');
      if (fmt === 'bold') wrapSelection('**', '**', 'bold');
      else if (fmt === 'italic') wrapSelection('*', '*', 'italic');
      else if (fmt === 'highlight') wrapSelection('==', '==', 'highlight');
      else if (fmt === 'code') wrapSelection('`', '`', 'code');
      else if (fmt === 'h2') toggleLinePrefix('## ');
      else if (fmt === 'task') toggleLinePrefix('- [ ] ');
      else if (fmt === 'quote') toggleLinePrefix('> ');
      else if (fmt === 'wiki') wrapSelection('[[', ']]', 'note');
      else if (fmt === 'link') wrapSelection('[', '](https://)', 'text');
    });
  });

  // Image paste, drag-drop, and picker upload
  async function uploadImageFile(file) {
    if (!file || !textarea) return;
    setStatus('Uploading image…', '');
    try {
      const resp = await fetch('/_/upload?name=' + encodeURIComponent(file.name || 'paste.png'), {
        method: 'POST',
        headers: { 'Content-Type': file.type || 'application/octet-stream' },
        body: file
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok || !data.path) {
        showToast(data.error || 'Image upload failed');
        setStatus('Upload failed', 'error');
        return;
      }
      const pos = textarea.selectionStart;
      insertUndoable(`![[${data.path}]]`, pos, textarea.selectionEnd);
      showToast('Attached ' + data.path);
    } catch (_) {
      showToast('Upload failed');
    }
  }

  if (imgFileInput) {
    imgFileInput.addEventListener('change', () => {
      if (imgFileInput.files && imgFileInput.files[0]) {
        uploadImageFile(imgFileInput.files[0]);
        imgFileInput.value = '';
      }
    });
  }
  document.querySelectorAll('[data-upload-image]').forEach((btn) =>
    btn.addEventListener('click', () => imgFileInput?.click())
  );

  // Shortest-unique-name [[ Wikilink Autocomplete ]]
  function hideWikiSuggest() {
    if (wikiSuggest) wikiSuggest.classList.remove('open');
  }

  async function updateWikiSuggest() {
    if (!textarea || !wikiSuggest) return;
    const pos = textarea.selectionStart;
    const before = textarea.value.slice(Math.max(0, pos - 80), pos);
    const match = before.match(/\[\[([^\[\]\n|]*)$/);
    if (!match) {
      hideWikiSuggest();
      return;
    }
    const query = match[1].toLowerCase();
    const list = await loadNotesIndex();
    const stemCounts = {};
    list.forEach((n) => {
      const stem = n.path.replace(/\.md$/i, '').split('/').pop().toLowerCase();
      stemCounts[stem] = (stemCounts[stem] || 0) + 1;
    });

    const matches = list
      .filter((n) =>
        n.title.toLowerCase().includes(query)
        || n.path.toLowerCase().includes(query)
        || (n.aliases || []).some((a) => a.toLowerCase().includes(query))
      )
      .slice(0, 8);

    if (matches.length === 0) {
      hideWikiSuggest();
      return;
    }

    suggestSelected = 0;
    wikiSuggest.innerHTML = '';
    matches.forEach((n, i) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'wiki-suggest-item' + (i === 0 ? ' selected' : '');
      const cleanPath = n.path.replace(/\.md$/i, '');
      const stem = cleanPath.split('/').pop();
      const shortTarget = stemCounts[stem.toLowerCase()] === 1 ? stem : cleanPath;
      const tSpan = document.createElement('span');
      tSpan.className = 'wiki-suggest-title';
      tSpan.textContent = n.title;
      const pSpan = document.createElement('span');
      pSpan.className = 'wiki-suggest-path';
      pSpan.textContent = n.path;
      btn.appendChild(tSpan);
      btn.appendChild(pSpan);
      btn.addEventListener('mousedown', (e) => {
        e.preventDefault();
        insertWikilink(match[1].length, shortTarget, n.title);
      });
      wikiSuggest.appendChild(btn);
    });
    wikiSuggest.classList.add('open');
  }

  function insertWikilink(typedLen, target, title) {
    if (!textarea) return;
    const pos = textarea.selectionStart;
    const start = pos - typedLen;
    const hasClosing = textarea.value.slice(pos, pos + 2) === ']]';
    const labelNeeded = target.toLowerCase() !== title.toLowerCase();
    const inner = labelNeeded ? `${target}|${title}` : target;
    const insertion = inner + (hasClosing ? '' : ']]');
    insertUndoable(insertion, start, pos);
    hideWikiSuggest();
  }

  if (textarea && editorForm) {
    syncEditorHighlight();
    updateWordCount();

    textarea.addEventListener('input', () => {
      editSeq++;
      syncEditorHighlight();
      updateWordCount();
      updateWikiSuggest();
      if (isAjaxEditor) {
        setStatus('Unsaved…', 'dirty');
        writeLocalDraft();
        clearTimeout(autosaveTimer);
        autosaveTimer = setTimeout(() => saveInPlace(null), 900);
      }
      clearTimeout(previewTimer);
      previewTimer = setTimeout(refreshPreview, 240);
    });

    textarea.addEventListener('paste', (e) => {
      const items = e.clipboardData ? Array.from(e.clipboardData.items || []) : [];
      const imgItem = items.find((it) => it.type && it.type.startsWith('image/'));
      if (imgItem) {
        e.preventDefault();
        const file = imgItem.getAsFile();
        if (file) uploadImageFile(file);
      }
    });

    textarea.addEventListener('dragover', (e) => { e.preventDefault(); });
    textarea.addEventListener('drop', (e) => {
      const files = e.dataTransfer ? Array.from(e.dataTransfer.files || []) : [];
      const img = files.find((f) => f.type && f.type.startsWith('image/'));
      if (img) {
        e.preventDefault();
        uploadImageFile(img);
      }
    });

    textarea.addEventListener('keydown', (e) => {
      if (wikiSuggest && wikiSuggest.classList.contains('open')) {
        const items = Array.from(wikiSuggest.querySelectorAll('.wiki-suggest-item'));
        if (e.key === 'ArrowDown') {
          e.preventDefault();
          suggestSelected = (suggestSelected + 1) % items.length;
          items.forEach((el, i) => el.classList.toggle('selected', i === suggestSelected));
          return;
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          suggestSelected = (suggestSelected - 1 + items.length) % items.length;
          items.forEach((el, i) => el.classList.toggle('selected', i === suggestSelected));
          return;
        } else if (e.key === 'Enter' || e.key === 'Tab') {
          e.preventDefault();
          items[suggestSelected]?.dispatchEvent(new MouseEvent('mousedown'));
          return;
        } else if (e.key === 'Escape') {
          e.preventDefault();
          hideWikiSuggest();
          return;
        }
      }

      if (e.key === 'Escape') {
        textarea.blur();
        return;
      }

      // Smart Enter: continue bullet lists, numbered lists, and task checklists
      if (e.key === 'Enter' && !e.shiftKey && !e.metaKey && !e.ctrlKey) {
        const pos = textarea.selectionStart;
        if (pos === textarea.selectionEnd) {
          const lineStart = textarea.value.lastIndexOf('\n', pos - 1) + 1;
          const line = textarea.value.slice(lineStart, pos);
          const taskEmpty = line.match(/^(\s*(?:[-*+]|\d+\.)\s+\[[ xX]\]\s*)$/);
          const listEmpty = line.match(/^(\s*(?:[-*+]|\d+\.)\s*)$/);
          if (taskEmpty || listEmpty) {
            e.preventDefault();
            insertUndoable('\n', lineStart, pos);
            return;
          }
          const taskMatch = line.match(/^(\s*)([-*+])\s+\[[ xX]\]\s+/);
          if (taskMatch) {
            e.preventDefault();
            insertUndoable(`\n${taskMatch[1]}${taskMatch[2]} [ ] `, pos, pos);
            return;
          }
          const bulletMatch = line.match(/^(\s*)([-*+])\s+/);
          if (bulletMatch) {
            e.preventDefault();
            insertUndoable(`\n${bulletMatch[1]}${bulletMatch[2]} `, pos, pos);
            return;
          }
          const numMatch = line.match(/^(\s*)(\d+)\.\s+/);
          if (numMatch) {
            e.preventDefault();
            insertUndoable(`\n${numMatch[1]}${parseInt(numMatch[2], 10) + 1}. `, pos, pos);
            return;
          }
        }
      }

      // Accessible Tab handling: NEVER trap keyboard focus on normal prose lines!
      // Indent/outdent on Tab only when text is selected or on a list/task/indented line;
      // Cmd/Ctrl+] and Cmd/Ctrl+[ always indent/outdent from anywhere.
      const isIndentShortcut = (e.metaKey || e.ctrlKey) && (e.key === ']' || e.key === '[');
      if (e.key === 'Tab' || isIndentShortcut) {
        const s = textarea.selectionStart;
        const end = textarea.selectionEnd;
        const lineStart = textarea.value.lastIndexOf('\n', s - 1) + 1;
        const lineEndIdx = textarea.value.indexOf('\n', s);
        const currLine = textarea.value.slice(lineStart, lineEndIdx === -1 ? textarea.value.length : lineEndIdx);
        const isListOrIndented = /^(\s*(?:[-*+]|\d+[.)])\s|  |\t)/.test(currLine);

        if (isIndentShortcut || s !== end || isListOrIndented) {
          e.preventDefault();
          const block = textarea.value.slice(lineStart, end);
          const lines = block.split('\n');
          const outdent = e.shiftKey || (isIndentShortcut && e.key === '[');
          if (outdent) {
            const outdented = lines.map((l) => l.replace(/^  |^\t/, '')).join('\n');
            insertUndoable(outdented, lineStart, end);
          } else if (s === end && !isIndentShortcut) {
            insertUndoable('  ', s, end);
          } else {
            const indented = lines.map((l) => '  ' + l).join('\n');
            insertUndoable(indented, lineStart, end);
          }
          return;
        }
      }

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'b') {
        e.preventDefault();
        wrapSelection('**', '**', 'bold');
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'i') {
        e.preventDefault();
        wrapSelection('*', '*', 'italic');
      }
    });

    editorForm.addEventListener('submit', (e) => {
      if (isAjaxEditor) {
        e.preventDefault();
        saveInPlace(null);
      } else if (!showingYaml && fmHiddenInput && fmHiddenInput.value) {
        textarea.value = fmHiddenInput.value + textarea.value;
        fmHiddenInput.value = '';
      }
    });

    // Always await any in-flight or queued save before leaving Edit mode!
    document.querySelectorAll('[data-mode-toggle]').forEach((modeToggle) => {
      if (!isAjaxEditor) return;
      modeToggle.addEventListener('click', async (e) => {
        if (inFlightPromise || editSeq > savedSeq) {
          e.preventDefault();
          const ok = await flushBeforeNavigate();
          if (ok) window.location.href = modeToggle.href;
        }
      });
    });

    // iOS Safari / mobile reliable background flush via fetch keepalive.
    // Cancels pending autosave timer AND applies the server revision if the tab stays alive,
    // falls back to normal saveInPlace() when payloads exceed the 64 KiB keepalive ceiling,
    // and reschedules autosave on any failure so edits NEVER stall at "Unsaved…"!
    function keepaliveFlush() {
      if (!isAjaxEditor || editSeq <= savedSeq || inFlightPromise || !pathInput) return;
      clearTimeout(autosaveTimer);
      writeLocalDraft();
      const seqToSave = editSeq;
      const snapshot = getFullDocumentText();
      const revToSend = revInput ? revInput.value : null;
      const bodyStr = JSON.stringify({
        path: pathInput.value,
        content: snapshot,
        expected_revision: revToSend
      });
      // Browser fetch({ keepalive: true }) rejects payloads > 64 KiB; use regular saveInPlace for large notes.
      if (new Blob([bodyStr]).size > 60000) {
        saveInPlace(null);
        return;
      }
      const scheduleRetryIfDirty = () => {
        if (editSeq > savedSeq) {
          clearTimeout(autosaveTimer);
          autosaveTimer = setTimeout(() => {
            if (editSeq > savedSeq) saveInPlace(null);
          }, 1200);
        }
      };
      try {
        const p = fetch('/_/save', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          keepalive: true,
          body: bodyStr
        })
          .then((r) => (r.ok ? r.json().catch(() => null) : null))
          .then((data) => {
            if (data && data.revision) {
              if (revInput) revInput.value = data.revision;
              if (seqToSave === editSeq && getFullDocumentText() === snapshot) {
                savedSeq = seqToSave;
                setStatus('Saved', 'saved');
                clearLocalDraft();
              } else {
                scheduleRetryIfDirty();
              }
            } else {
              scheduleRetryIfDirty();
            }
          })
          .catch(() => {
            scheduleRetryIfDirty();
          })
          .finally(() => {
            if (inFlightPromise === p) inFlightPromise = null;
          });
        inFlightPromise = p;
      } catch (_) {
        scheduleRetryIfDirty();
      }
    }

    document.addEventListener('visibilitychange', () => {
      if (document.visibilityState === 'hidden') {
        keepaliveFlush();
      } else if (document.visibilityState === 'visible' && editSeq > savedSeq && !inFlightPromise) {
        saveInPlace(null);
      }
    });
    window.addEventListener('pagehide', keepaliveFlush);
    window.addEventListener('beforeunload', (e) => {
      if (isAjaxEditor && editSeq > savedSeq) {
        e.preventDefault();
        e.returnValue = '';
      }
    });
  }

  // ---------- Interactive Force-Directed Vault Graph (/graph) with Keyboard Navigation ----------
  const graphCanvas = document.getElementById('vault-graph-canvas');
  if (graphCanvas) {
    const ctx = graphCanvas.getContext('2d');
    const filterInput = document.getElementById('graph-filter');
    const resetBtn = document.getElementById('graph-reset');
    const nodeListEl = document.getElementById('graph-node-list');

    const folderColors = {
      '00-inbox': '#e0af68',
      '10-projects': '#b392ff',
      '20-areas': '#44cf6e',
      '30-resources': '#7dcfff',
      '40-archive': '#898f9a',
      'daily': '#ff7a90',
      'people': '#2ac3de'
    };

    let nodes = [];
    let edges = [];
    let hovered = null;
    let focusedIdx = -1;
    let dragged = null;
    let panX = 0, panY = 0, zoom = 1;
    let isPanning = false, panStartX = 0, panStartY = 0;

    function resizeCanvas() {
      const dpr = window.devicePixelRatio || 1;
      const rect = graphCanvas.getBoundingClientRect();
      graphCanvas.width = Math.max(1, Math.floor(rect.width * dpr));
      graphCanvas.height = Math.max(1, Math.floor(rect.height * dpr));
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    }
    resizeCanvas();
    window.addEventListener('resize', resizeCanvas);

    fetch('/_/graph').then((r) => r.json()).then((data) => {
      const rect = graphCanvas.getBoundingClientRect();
      const panelEl = document.querySelector('.graph-node-panel');
      const panelOffset = (panelEl && panelEl.open && rect.width > 640) ? 95 : 0;
      const cx = (rect.width - panelOffset) / 2;
      const cy = rect.height / 2 + 12;
      nodes = (data.nodes || []).map((n, i) => {
        const angle = (i / Math.max(1, data.nodes.length)) * Math.PI * 2 + 0.35;
        const rad = Math.min(cx, cy) * 0.48;
        return {
          ...n,
          x: cx + Math.cos(angle) * rad,
          y: cy + Math.sin(angle) * rad,
          vx: 0,
          vy: 0,
          r: Math.min(14, 6 + Math.sqrt(n.degree || 0) * 3)
        };
      });
      const byPath = Object.fromEntries(nodes.map((n) => [n.path, n]));
      edges = (data.edges || [])
        .map((e) => ({ source: byPath[e.source], target: byPath[e.target] }))
        .filter((e) => e.source && e.target);

      // Populate keyboard-accessible node index
      if (nodeListEl) {
        nodeListEl.innerHTML = '';
        nodes.forEach((n, idx) => {
          const li = document.createElement('li');
          const a = document.createElement('a');
          a.href = '/note?path=' + encodeURIComponent(n.path);
          a.addEventListener('focus', () => { focusedIdx = idx; hovered = n; wakeGraph(false); });
          a.addEventListener('blur', () => { hovered = null; wakeGraph(false); });
          const titleSpan = document.createElement('span');
          titleSpan.style.overflow = 'hidden';
          titleSpan.style.textOverflow = 'ellipsis';
          titleSpan.style.whiteSpace = 'nowrap';
          titleSpan.textContent = n.title;
          const degSpan = document.createElement('span');
          degSpan.style.color = 'var(--text-faint)';
          degSpan.textContent = String(n.degree || 0);
          a.appendChild(titleSpan);
          a.appendChild(degSpan);
          li.appendChild(a);
          nodeListEl.appendChild(li);
        });
      }

      // Keyboard navigation directly on the focused graph canvas
      graphCanvas.addEventListener('keydown', (e) => {
        if (!nodes.length) return;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
          e.preventDefault();
          focusedIdx = (focusedIdx + 1) % nodes.length;
          hovered = nodes[focusedIdx];
          wakeGraph(false);
          showToast(`Graph node: ${hovered.title} (Enter to open)`);
        } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
          e.preventDefault();
          focusedIdx = (focusedIdx - 1 + nodes.length) % nodes.length;
          hovered = nodes[focusedIdx];
          wakeGraph(false);
          showToast(`Graph node: ${hovered.title} (Enter to open)`);
        } else if (e.key === 'Enter' && focusedIdx >= 0 && nodes[focusedIdx]) {
          e.preventDefault();
          window.location.href = '/note?path=' + encodeURIComponent(nodes[focusedIdx].path);
        }
      });

      let rafId = null;
      let tickCount = 0;
      const prefersReducedMotion = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

      function simulatePhysicsTick(w, h, panelEl) {
        const panelOffset = (panelEl && panelEl.open && w > 640) ? 145 : 0;
        const targetCx = (w - panelOffset) / 2;
        const targetCy = h / 2 + 28;
        for (let i = 0; i < nodes.length; i++) {
          const a = nodes[i];
          a.vx += (targetCx - a.x) * 0.0014;
          a.vy += (targetCy - a.y) * 0.0014;
          for (let j = i + 1; j < nodes.length; j++) {
            const b = nodes[j];
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            const d2 = dx * dx + dy * dy + 1;
            const force = 6200 / d2;
            const d = Math.sqrt(d2);
            const fx = (dx / d) * force;
            const fy = (dy / d) * force;
            a.vx -= fx; a.vy -= fy;
            b.vx += fx; b.vy += fy;
          }
        }
        for (const e of edges) {
          const dx = e.target.x - e.source.x;
          const dy = e.target.y - e.source.y;
          const d = Math.sqrt(dx * dx + dy * dy) || 1;
          const f = (d - 145) * 0.014;
          const fx = (dx / d) * f;
          const fy = (dy / d) * f;
          e.source.vx += fx; e.source.vy += fy;
          e.target.vx -= fx; e.target.vy -= fy;
        }
        let maxSpeed = 0;
        const padX = w <= 820 ? 44 : 70;
        const minY = w <= 820 ? 96 : 78;
        const maxY = w <= 820 ? Math.max(minY + 40, h - 134) : h - 72;
        for (const n of nodes) {
          if (n === dragged) { n.vx = 0; n.vy = 0; continue; }
          n.vx *= 0.85; n.vy *= 0.85;
          maxSpeed = Math.max(maxSpeed, Math.hypot(n.vx, n.vy));
          n.x = Math.max(padX, Math.min(w - padX, n.x + n.vx));
          n.y = Math.max(minY, Math.min(maxY, n.y + n.vy));
          // Keep nodes clear of the open Graph Nodes overlay during initial default-view settling
          if (panelEl && panelEl.open && w > 640 && !dragged && zoom === 1 && panX === 0 && panY === 0) {
            const pRect = panelEl.getBoundingClientRect();
            const cRect = graphCanvas.getBoundingClientRect();
            const pLeft = pRect.left - cRect.left - 36;
            const pBottom = pRect.bottom - cRect.top + 48;
            if (n.x > pLeft && n.y < pBottom) {
              if (pBottom - n.y < n.x - pLeft) n.y = pBottom;
              else n.x = pLeft;
            }
          }
        }
        tickCount++;
        return maxSpeed;
      }

      function drawGraph(w, h) {
        const q = (filterInput?.value || '').trim().toLowerCase();
        const cs = getComputedStyle(document.documentElement);
        const bgCol = cs.getPropertyValue('--bg-primary').trim() || '#1e1e1e';
        const textCol = cs.getPropertyValue('--text').trim() || '#dcddde';
        const edgeCol = cs.getPropertyValue('--graph-edge').trim() || '#6f7589';
        const accentCol = cs.getPropertyValue('--accent').trim() || '#b392ff';

        ctx.clearRect(0, 0, w, h);
        ctx.save();
        ctx.translate(panX, panY);
        ctx.scale(zoom, zoom);

        // Precompute O(E) hovered-neighbor set and edge vertical bias map once per frame (O(V + E))
        let hoveredNeighbors = null;
        if (hovered) {
          hoveredNeighbors = new Set([hovered]);
        }
        const dySumMap = new Map();

        // Pass 1: Draw all edges underneath
        for (const e of edges) {
          const active = hovered && (e.source === hovered || e.target === hovered);
          if (active && hoveredNeighbors) {
            hoveredNeighbors.add(e.source);
            hoveredNeighbors.add(e.target);
          }
          dySumMap.set(e.source, (dySumMap.get(e.source) || 0) + (e.target.y - e.source.y));
          dySumMap.set(e.target, (dySumMap.get(e.target) || 0) + (e.source.y - e.target.y));
          ctx.beginPath();
          ctx.moveTo(e.source.x, e.source.y);
          ctx.lineTo(e.target.x, e.target.y);
          ctx.strokeStyle = active ? accentCol : edgeCol;
          ctx.lineWidth = active ? 2.4 : 1.5;
          ctx.globalAlpha = hovered && !active ? 0.3 : 0.92;
          ctx.stroke();
        }

        // Pass 2: Draw all node circles
        for (const n of nodes) {
          const matchesFilter = !q || n.title.toLowerCase().includes(q) || n.path.toLowerCase().includes(q);
          const connected = !hoveredNeighbors || hoveredNeighbors.has(n);
          ctx.globalAlpha = matchesFilter && connected ? 1 : 0.22;
          ctx.beginPath();
          ctx.arc(n.x, n.y, n === hovered ? n.r + 2.5 : n.r, 0, Math.PI * 2);
          ctx.fillStyle = folderColors[n.folder] || accentCol;
          ctx.fill();
          if (n.starred || n === hovered) {
            ctx.strokeStyle = textCol;
            ctx.lineWidth = 1.6;
            ctx.stroke();
          }
        }

        ctx.restore();

        // Pass 3: Draw labels in crisp 12px screen space for VISIBLE nodes only (no ghost labels!),
        // clamped both horizontally AND vertically clear of controls & legend at every zoom level.
        ctx.save();
        ctx.font = '12px -apple-system, BlinkMacSystemFont, Inter, sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        const cRect = graphCanvas.getBoundingClientRect();
        const ctrlRect = document.querySelector('.graph-controls')?.getBoundingClientRect();
        const legRect = document.querySelector('.graph-legend')?.getBoundingClientRect();
        const panelEl = document.querySelector('.graph-node-panel');
        const panelRect = (panelEl && getComputedStyle(panelEl).display !== 'none') ? panelEl.getBoundingClientRect() : null;
        const navEl = document.querySelector('.mobile-bar');
        const navRect = (navEl && getComputedStyle(navEl).display !== 'none') ? navEl.getBoundingClientRect() : null;
        const ctrlBox = ctrlRect ? {
          left: ctrlRect.left - cRect.left,
          right: ctrlRect.right - cRect.left,
          top: ctrlRect.top - cRect.top,
          bottom: ctrlRect.bottom - cRect.top
        } : null;
        const legBox = legRect ? {
          left: legRect.left - cRect.left,
          right: legRect.right - cRect.left,
          top: legRect.top - cRect.top,
          bottom: legRect.bottom - cRect.top
        } : null;
        const panelBox = panelRect ? {
          left: panelRect.left - cRect.left,
          right: panelRect.right - cRect.left,
          top: panelRect.top - cRect.top,
          bottom: panelRect.bottom - cRect.top
        } : null;
        const visibleBottom = navRect ? Math.min(h, navRect.top - cRect.top) : h;
        const maxPillW = Math.max(40, w - 16);
        const maxTextW = Math.max(24, maxPillW - 12);
        for (const n of nodes) {
          const sx = n.x * zoom + panX;
          const sy = n.y * zoom + panY;
          const rScreen = (n === hovered ? n.r + 2.5 : n.r) * zoom;
          // Cull labels whenever the node itself is outside the visible canvas or behind
          // `.graph-controls`, `.graph-legend`, `.graph-node-panel`, or the mobile bottom nav
          // (exact 2D bounding-box check so desktop nodes beside overlays stay 100% visible!).
          if (sx < -rScreen || sx > w + rScreen || sy < -rScreen) continue;
          if (navRect ? (sy >= visibleBottom) : (sy > h + rScreen)) continue;
          if (ctrlBox && sx >= ctrlBox.left && sx <= ctrlBox.right && sy >= ctrlBox.top && sy <= ctrlBox.bottom) continue;
          if (legBox && sx >= legBox.left && sx <= legBox.right && sy >= legBox.top && sy <= legBox.bottom) continue;
          if (panelBox && sx >= panelBox.left && sx <= panelBox.right && sy >= panelBox.top && sy <= panelBox.bottom) continue;
          const matchesFilter = !q || n.title.toLowerCase().includes(q) || n.path.toLowerCase().includes(q);
          const connected = !hoveredNeighbors || hoveredNeighbors.has(n);
          const alpha = matchesFilter && connected ? 1 : 0.22;
          // Place label ABOVE the node when its connected edges predominantly head downward,
          // so edges never pass underneath a node's title label!
          const dySum = dySumMap.get(n) || 0;
          const rawLabelY = dySum > 20 ? (sy - rScreen - 14) : (sy + rScreen + 14);
          let labelText = n.title;
          let tw = ctx.measureText(labelText).width;
          if (tw > maxTextW) {
            while (labelText.length > 1 && ctx.measureText(labelText + '…').width > maxTextW) {
              labelText = labelText.slice(0, -1);
            }
            labelText = labelText.trimEnd() + '…';
            tw = ctx.measureText(labelText).width;
          }
          const pw = Math.min(maxPillW, tw + 12);
          const ph = 18;
          const rawPx = sx - pw / 2;
          const px = Math.max(8, Math.min(w - 8 - pw, rawPx));
          const labelX = px + pw / 2;
          const overlapsCtrlX = ctrlBox && px < ctrlBox.right + 4 && (px + pw) > ctrlBox.left - 4;
          const overlapsPanelX = panelBox && px < panelBox.right + 4 && (px + pw) > panelBox.left - 4;
          const overlapsLegX = legBox && px < legBox.right + 4 && (px + pw) > legBox.left - 4;
          let minPy = 4;
          if (overlapsCtrlX) minPy = Math.max(minPy, ctrlBox.bottom + 6);
          if (overlapsPanelX) minPy = Math.max(minPy, panelBox.bottom + 6);
          const maxPy = Math.max(minPy, (overlapsLegX ? Math.min(visibleBottom - 4, legBox.top - 6) : (visibleBottom - 4)) - ph);
          const py = Math.max(minPy, Math.min(maxPy, rawLabelY - ph / 2));
          const labelY = py + ph / 2;
          ctx.globalAlpha = alpha;
          ctx.fillStyle = bgCol;
          ctx.beginPath();
          if (ctx.roundRect) ctx.roundRect(px, py, pw, ph, 6);
          else ctx.rect(px, py, pw, ph);
          ctx.fill();
          ctx.fillStyle = textCol;
          ctx.fillText(labelText, labelX, labelY);
        }

        ctx.restore();
      }

      function step() {
        rafId = null;
        const w = graphCanvas.getBoundingClientRect().width;
        const h = graphCanvas.getBoundingClientRect().height;
        const panelEl = document.querySelector('.graph-node-panel');
        const maxSpeed = prefersReducedMotion ? 0 : simulatePhysicsTick(w, h, panelEl);
        drawGraph(w, h);
        // Stop animation loop once settled (0% idle CPU) or when user prefers reduced motion.
        if (!prefersReducedMotion && (dragged || tickCount < 140 || maxSpeed >= 0.04)) {
          rafId = requestAnimationFrame(step);
        }
      }

      function wakeGraph(reheat) {
        if (prefersReducedMotion) {
          const w = graphCanvas.getBoundingClientRect().width;
          const h = graphCanvas.getBoundingClientRect().height;
          const panelEl = document.querySelector('.graph-node-panel');
          if (reheat) {
            for (let t = 0; t < 140; t++) simulatePhysicsTick(w, h, panelEl);
          }
          drawGraph(w, h);
          return;
        }
        if (reheat) tickCount = Math.min(tickCount, 90);
        if (!rafId) rafId = requestAnimationFrame(step);
      }

      if (prefersReducedMotion) {
        const w = graphCanvas.getBoundingClientRect().width;
        const h = graphCanvas.getBoundingClientRect().height;
        const panelEl = document.querySelector('.graph-node-panel');
        for (let t = 0; t < 140; t++) simulatePhysicsTick(w, h, panelEl);
        drawGraph(w, h);
      } else {
        wakeGraph(false);
      }

      filterInput?.addEventListener('input', () => wakeGraph(false));
      window.addEventListener('resize', () => wakeGraph(true));
      document.querySelector('.graph-node-panel')?.addEventListener('toggle', () => wakeGraph(true));
      document.querySelectorAll('[data-toggle-theme]').forEach((b) => b.addEventListener('click', () => setTimeout(() => wakeGraph(false), 30)));
      graphCanvas._wakeGraph = wakeGraph;
    }).catch(() => {});

    function toWorld(ev) {
      const rect = graphCanvas.getBoundingClientRect();
      return {
        x: (ev.clientX - rect.left - panX) / zoom,
        y: (ev.clientY - rect.top - panY) / zoom
      };
    }

    function hitNode(wx, wy) {
      const hitPad = 8 / Math.max(0.35, zoom);
      let best = null;
      let bestDist = Infinity;
      for (const n of nodes) {
        const d = Math.hypot(n.x - wx, n.y - wy);
        if (d <= n.r + hitPad && d < bestDist) {
          best = n;
          bestDist = d;
        }
      }
      return best;
    }

    function zoomAt(factor, anchorX, anchorY) {
      const nextZoom = Math.min(3.0, Math.max(0.35, zoom * factor));
      if (Math.abs(nextZoom - zoom) < 1e-6) return;
      const ratio = nextZoom / zoom;
      panX = anchorX - (anchorX - panX) * ratio;
      panY = anchorY - (anchorY - panY) * ratio;
      zoom = nextZoom;
      graphCanvas._wakeGraph?.(false);
    }

    let pointerMoved = false;
    let downX = 0;
    let downY = 0;
    const activePointers = new Map();
    let pinchLastDist = 0;
    let pinchLastMid = null;
    function endGraphDrag(openOnTap, endedPointerId) {
      if (endedPointerId !== undefined && endedPointerId !== null) {
        activePointers.delete(endedPointerId);
        if (graphCanvas.hasPointerCapture?.(endedPointerId)) {
          try { graphCanvas.releasePointerCapture(endedPointerId); } catch {}
        }
      } else {
        for (const pid of activePointers.keys()) {
          if (graphCanvas.hasPointerCapture?.(pid)) {
            try { graphCanvas.releasePointerCapture(pid); } catch {}
          }
        }
        activePointers.clear();
      }
      if (activePointers.size < 2) {
        pinchLastDist = 0;
        pinchLastMid = null;
      }
      if (openOnTap && dragged && !pointerMoved && activePointers.size === 0) {
        window.location.href = '/note?path=' + encodeURIComponent(dragged.path);
      }
      if (activePointers.size === 1) {
        const [rem] = activePointers.values();
        dragged = null;
        isPanning = true;
        pointerMoved = true;
        downX = rem.x;
        downY = rem.y;
        panStartX = rem.x - panX;
        panStartY = rem.y - panY;
        return;
      }
      const wasActive = Boolean(dragged || isPanning);
      dragged = null;
      isPanning = false;
      if (wasActive) graphCanvas._wakeGraph?.(false);
    }
    graphCanvas.addEventListener('pointerdown', (e) => {
      activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      try { graphCanvas.setPointerCapture?.(e.pointerId); } catch {}
      if (activePointers.size === 2) {
        // Enter 2-finger pinch-to-zoom mode cleanly
        const pts = Array.from(activePointers.values());
        pinchLastDist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y) || 1;
        pinchLastMid = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
        dragged = null;
        isPanning = false;
        pointerMoved = true;
        return;
      }
      if (activePointers.size > 2) return;
      pointerMoved = false;
      downX = e.clientX;
      downY = e.clientY;
      const w = toWorld(e);
      const hit = hitNode(w.x, w.y);
      if (hit) {
        dragged = hit;
        graphCanvas._wakeGraph?.(true);
      } else {
        isPanning = true;
        panStartX = e.clientX - panX;
        panStartY = e.clientY - panY;
      }
    });
    graphCanvas.addEventListener('pointermove', (e) => {
      if (activePointers.has(e.pointerId)) {
        activePointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      }
      if (activePointers.size >= 2) {
        const pts = Array.from(activePointers.values());
        const dist = Math.hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y);
        const mid = { x: (pts[0].x + pts[1].x) / 2, y: (pts[0].y + pts[1].y) / 2 };
        const rect = graphCanvas.getBoundingClientRect();
        if (pinchLastDist > 0 && dist > 4) {
          if (pinchLastMid) {
            panX += (mid.x - pinchLastMid.x);
            panY += (mid.y - pinchLastMid.y);
          }
          zoomAt(dist / pinchLastDist, mid.x - rect.left, mid.y - rect.top);
        }
        pinchLastDist = dist;
        pinchLastMid = mid;
        return;
      }
      if ((dragged || isPanning) && e.buttons === 0 && e.pointerType === 'mouse') {
        endGraphDrag(false, e.pointerId);
      }
      const w = toWorld(e);
      if (dragged) {
        if (Math.hypot(e.clientX - downX, e.clientY - downY) > 5) {
          pointerMoved = true;
          dragged.x = w.x;
          dragged.y = w.y;
          graphCanvas._wakeGraph?.(true);
        }
      } else if (isPanning) {
        if (Math.hypot(e.clientX - downX, e.clientY - downY) > 5) {
          pointerMoved = true;
          panX = e.clientX - panStartX;
          panY = e.clientY - panStartY;
          graphCanvas._wakeGraph?.(false);
        }
      } else {
        const nextHover = hitNode(w.x, w.y);
        if (nextHover !== hovered) {
          hovered = nextHover;
          graphCanvas.style.cursor = hovered ? 'pointer' : 'grab';
          graphCanvas._wakeGraph?.(false);
        }
      }
    });
    graphCanvas.addEventListener('pointerup', (e) => endGraphDrag(true, e.pointerId));
    graphCanvas.addEventListener('pointercancel', (e) => endGraphDrag(false, e.pointerId));
    window.addEventListener('pointerup', (e) => { if (activePointers.has(e.pointerId)) endGraphDrag(false, e.pointerId); });
    window.addEventListener('pointercancel', (e) => { if (activePointers.has(e.pointerId)) endGraphDrag(false, e.pointerId); });
    window.addEventListener('blur', () => endGraphDrag(false, null));
    graphCanvas.addEventListener('wheel', (e) => {
      e.preventDefault();
      const rect = graphCanvas.getBoundingClientRect();
      const dyPx = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaMode === 2 ? e.deltaY * 120 : e.deltaY;
      const delta = Math.max(-120, Math.min(120, dyPx));
      const factor = Math.pow(0.996, delta);
      zoomAt(factor, e.clientX - rect.left, e.clientY - rect.top);
    }, { passive: false });
    document.getElementById('graph-zoom-in')?.addEventListener('click', () => {
      const rect = graphCanvas.getBoundingClientRect();
      zoomAt(1.25, rect.width / 2, rect.height / 2);
    });
    document.getElementById('graph-zoom-out')?.addEventListener('click', () => {
      const rect = graphCanvas.getBoundingClientRect();
      zoomAt(0.8, rect.width / 2, rect.height / 2);
    });
    resetBtn?.addEventListener('click', () => { panX = 0; panY = 0; zoom = 1; graphCanvas._wakeGraph?.(true); });
  }

  // ---------- Global Keyboard Shortcuts ----------
  document.addEventListener('keydown', async (e) => {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      openSwitcher();
    } else if (mod && e.key.toLowerCase() === 'j') {
      e.preventDefault();
      openCapture();
    } else if (mod && e.key.toLowerCase() === 's') {
      if (isAjaxEditor) {
        e.preventDefault();
        clearTimeout(autosaveTimer);
        saveInPlace(null);
      } else if (editorForm) {
        e.preventDefault();
        editorForm.requestSubmit();
      }
    } else if (mod && e.key.toLowerCase() === 'e') {
      const toggleLink = document.querySelector('[data-mode-toggle]');
      if (toggleLink) {
        e.preventDefault();
        if (isAjaxEditor && (inFlightPromise || editSeq > savedSeq)) {
          const ok = await flushBeforeNavigate();
          if (!ok) return;
        }
        window.location.href = toggleLink.href;
      }
    }
  });
})();
"#;
