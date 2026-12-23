import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { SkillDetailWindow } from './app/SkillDetailWindow';
import { FileWindow } from './app/FileWindow';
import './styles/tokens.css';
import './styles/base.css';
import './styles/shell.css';
import './styles/chat.css';
import './styles/settings.css';
import './styles/file-kind.css';
// 手机版覆盖层：全部规则都在 @media (max-width: 768px) 内，桌面壳（minWidth 900）不命中。
import './styles/mobile.css';

declare global {
  interface Window {
    /** Injected by Rust before load when this webview is a skill detail window. */
    __REAL_SKILL__?: string;
    /** Injected by Rust before load when this webview is a standalone file preview window. */
    __REAL_FILE__?: string;
  }
}

// One bundle serves every window; skill detail and standalone file preview route themselves.
const skillName = window.__REAL_SKILL__;
const filePath = window.__REAL_FILE__;

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    {skillName ? (
      <SkillDetailWindow name={skillName} />
    ) : filePath ? (
      <FileWindow path={filePath} />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
