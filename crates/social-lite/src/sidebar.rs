pub const SIDEBAR_LOGICAL_WIDTH: f64 = 58.0;

/// Ultra-lightweight native-feeling HTML/SVG vertical sidebar (~6 KB, zero external assets).
/// Communicates with Rust via `window.ipc.postMessage(...)` and receives live state updates
/// via `window.__updateSidebar(stateJson)`.
pub const SIDEBAR_HTML: &str = r##"<!DOCTYPE html>
<html lang="vi">
<head>
<meta charset="utf-8" />
<style>
  * { box-sizing: border-box; margin: 0; padding: 0; user-select: none; -webkit-user-select: none; }
  html, body {
    width: 100%; height: 100%; overflow: hidden;
    background: #111622;
    color: #cbd5e1;
    font-family: 'Segoe UI', system-ui, -apple-system, sans-serif;
  }
  .rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    height: 100%;
    padding: 10px 0 8px 0;
    border-right: 1px solid rgba(255, 255, 255, 0.08);
    background: linear-gradient(180deg, #131a29 0%, #0d121d 100%);
  }
  .group {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    width: 100%;
  }
  .tab-btn {
    position: relative;
    width: 42px;
    height: 42px;
    border-radius: 12px;
    border: 1px solid rgba(255, 255, 255, 0.06);
    background: rgba(255, 255, 255, 0.04);
    color: #94a3b8;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: transform 0.12s ease, background 0.15s ease, border-color 0.15s ease, opacity 0.15s ease;
    outline: none;
  }
  .tab-btn:hover {
    background: rgba(255, 255, 255, 0.11);
    color: #fff;
    transform: translateY(-1px);
  }
  .tab-btn.unloaded {
    opacity: 0.52;
  }
  .tab-btn.unloaded:hover {
    opacity: 0.92;
  }
  .tab-btn.sleeping {
    opacity: 0.72;
    border-style: dashed;
    border-color: rgba(167, 139, 250, 0.45);
  }
  .tab-btn.active {
    opacity: 1;
    color: #fff;
    border-color: rgba(255, 255, 255, 0.25);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
  }
  .tab-btn.active::before {
    content: '';
    position: absolute;
    left: -8px;
    top: 8px;
    bottom: 8px;
    width: 3.5px;
    border-radius: 0 4px 4px 0;
    background: var(--accent, #38bdf8);
  }
  .tab-btn[data-app="zalo"]      { --accent: #0068ff; }
  .tab-btn[data-app="youtube"]   { --accent: #ff1744; }
  .tab-btn[data-app="messenger"] { --accent: #9d4edd; }
  .tab-btn[data-app="facebook"]  { --accent: #1877f2; }

  .tab-btn.active[data-app="zalo"]      { background: rgba(0, 104, 255, 0.24); border-color: rgba(0, 104, 255, 0.7); }
  .tab-btn.active[data-app="youtube"]   { background: rgba(255, 23, 68, 0.22); border-color: rgba(255, 23, 68, 0.7); }
  .tab-btn.active[data-app="messenger"] { background: rgba(157, 78, 221, 0.25); border-color: rgba(157, 78, 221, 0.75); }
  .tab-btn.active[data-app="facebook"]  { background: rgba(24, 119, 242, 0.24); border-color: rgba(24, 119, 242, 0.7); }

  .tab-btn svg { width: 22px; height: 22px; display: block; }

  .badge {
    position: absolute;
    top: -4px;
    right: -4px;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    border-radius: 9px;
    background: #ef4444;
    color: #fff;
    font-size: 10px;
    font-weight: 700;
    line-height: 17px;
    text-align: center;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
    display: none;
  }
  .badge.show { display: block; }

  .dot {
    position: absolute;
    bottom: 2px;
    right: 2px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    border: 1.5px solid #111622;
    display: none;
  }
  .dot.loaded   { display: block; background: #22c55e; }
  .dot.sleeping { display: block; background: #a78bfa; }
  .dot.audio    { display: block; background: #38bdf8; box-shadow: 0 0 6px #38bdf8; }

  .divider {
    width: 28px;
    height: 1px;
    background: rgba(255, 255, 255, 0.1);
    margin: 2px 0;
  }
  .util-btn {
    width: 36px;
    height: 32px;
    border-radius: 9px;
    border: 1px solid transparent;
    background: rgba(255, 255, 255, 0.03);
    color: #94a3b8;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: background 0.15s ease, color 0.15s ease;
    font-size: 14px;
    outline: none;
  }
  .util-btn:hover {
    background: rgba(255, 255, 255, 0.12);
    color: #f8fafc;
  }
  .util-btn.warn {
    color: #f87171;
    background: rgba(239, 68, 68, 0.14);
  }
  .util-btn.shield-on {
    color: #4ade80;
    background: rgba(34, 197, 94, 0.14);
    border-color: rgba(34, 197, 94, 0.35);
  }
  .util-btn svg { width: 16px; height: 16px; }
  .ram-pill {
    width: 46px;
    padding: 4px 2px;
    border-radius: 8px;
    border: 1px solid rgba(56, 189, 248, 0.25);
    background: rgba(56, 189, 248, 0.09);
    color: #7dd3fc;
    font-size: 10px;
    font-weight: 700;
    text-align: center;
    cursor: pointer;
    letter-spacing: -0.2px;
    transition: background 0.15s ease, color 0.15s ease;
  }
  .ram-pill:hover {
    background: rgba(56, 189, 248, 0.22);
    color: #ffffff;
  }
</style>
</head>
<body>
<div class="rail">
  <div class="group">
    <button class="tab-btn active" data-app="zalo" title="Zalo (Ctrl+1) • Chuột phải để đóng tab (0 MB)">
      <svg viewBox="0 0 24 24" fill="none">
        <rect x="2" y="2" width="20" height="20" rx="6" fill="#0068FF"/>
        <path d="M7.5 8.5H16.5L7.5 15.5H16.5" stroke="#FFF" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
      <span class="badge" id="badge-zalo"></span>
      <span class="dot loaded" id="dot-zalo"></span>
    </button>

    <button class="tab-btn unloaded" data-app="youtube" title="YouTube (Ctrl+2) • Bấm để nạp • Chuột phải để đóng tab (0 MB)">
      <svg viewBox="0 0 24 24" fill="none">
        <rect x="2" y="4.5" width="20" height="15" rx="4.5" fill="#FF0033"/>
        <path d="M10 9L15.5 12L10 15V9Z" fill="#FFF"/>
      </svg>
      <span class="badge" id="badge-youtube"></span>
      <span class="dot" id="dot-youtube"></span>
    </button>

    <button class="tab-btn unloaded" data-app="messenger" title="Messenger (Ctrl+3) • Chung phiên Facebook • Chuột phải để đóng tab (0 MB)">
      <svg viewBox="0 0 24 24" fill="none">
        <defs>
          <linearGradient id="mg" x1="3" y1="21" x2="21" y2="3" gradientUnits="userSpaceOnUse">
            <stop stop-color="#0084FF"/>
            <stop offset="0.55" stop-color="#A033FF"/>
            <stop offset="1" stop-color="#FF5280"/>
          </linearGradient>
        </defs>
        <path d="M12 2.5C6.48 2.5 2 6.66 2 11.8C2 14.72 3.45 17.32 5.72 19.02V22L8.58 20.43C9.66 20.73 10.81 20.9 12 20.9C17.52 20.9 22 16.74 22 11.6C22 6.66 17.52 2.5 12 2.5Z" fill="url(#mg)"/>
        <path d="M12.95 14.3L10.4 11.6L5.5 14.3L10.9 8.6L13.5 11.3L18.35 8.6L12.95 14.3Z" fill="#FFF"/>
      </svg>
      <span class="badge" id="badge-messenger"></span>
      <span class="dot" id="dot-messenger"></span>
    </button>

    <button class="tab-btn unloaded" data-app="facebook" title="Facebook (Ctrl+4) • Tự ngủ sau 3p để tiết kiệm RAM • Chuột phải để đóng tab (0 MB)">
      <svg viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="10" fill="#1877F2"/>
        <path d="M15.4 12.6L15.8 10H13.3V8.3C13.3 7.58 13.65 6.9 14.78 6.9H15.95V4.68C15.95 4.68 14.9 4.5 13.9 4.5C11.8 4.5 10.45 5.77 10.45 8.05V10H8.15V12.6H10.45V19.9C10.95 19.97 11.47 20 12 20C12.45 20 12.88 19.97 13.3 19.9V12.6H15.4Z" fill="#FFF"/>
      </svg>
      <span class="badge" id="badge-facebook"></span>
      <span class="dot" id="dot-facebook"></span>
    </button>
  </div>

  <div class="group">
    <div class="divider"></div>
    <button class="util-btn" id="btn-reload" title="Tải lại tab hiện tại (F5)">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <path d="M21 12a9 9 0 1 1-2.64-6.36"/>
        <polyline points="21 3 21 9 15 9"/>
      </svg>
    </button>
    <button class="util-btn" id="btn-mute" title="Tắt / Bật tiếng tab hiện tại">
      <svg id="icon-vol-on" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
        <path d="M15.54 8.46a5 5 0 0 1 0 7.07"/>
        <path d="M19.07 4.93a10 10 0 0 1 0 14.14"/>
      </svg>
      <svg id="icon-vol-off" style="display:none" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/>
        <line x1="23" y1="9" x2="17" y2="15"/>
        <line x1="17" y1="9" x2="23" y2="15"/>
      </svg>
    </button>
    <button class="util-btn shield-on" id="btn-adblock" title="Chặn quảng cáo: ĐANG BẬT • Bấm để bật/tắt">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z"/>
        <polyline points="9 12 11 14 15 10"/>
      </svg>
    </button>
    <button class="util-btn" id="btn-sleep" title="Cho các tab đang ẩn đi ngủ & giải phóng RAM ngay">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/>
      </svg>
    </button>
    <button class="util-btn" id="btn-disk" title="Dọn dung lượng ổ đĩa (Giữ nguyên đăng nhập)">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round">
        <polyline points="3 6 5 6 21 6"/>
        <path d="M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6"/>
        <path d="M10 11v6M14 11v6"/>
      </svg>
    </button>
    <button class="ram-pill" id="btn-ram" title="Bấm để giải phóng RAM ngay">RAM</button>
  </div>
</div>

<script>
(function() {
  const send = (msg) => {
    if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(msg);
  };

  document.querySelectorAll('.tab-btn').forEach((btn) => {
    const app = btn.dataset.app;
    btn.addEventListener('click', () => send('switch:' + app));
    btn.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      send('unload:' + app);
    });
  });

  document.getElementById('btn-reload').addEventListener('click', () => send('reload'));
  document.getElementById('btn-mute').addEventListener('click', () => send('mute'));
  document.getElementById('btn-adblock').addEventListener('click', () => send('adblock'));
  document.getElementById('btn-sleep').addEventListener('click', () => send('sleep_others'));
  document.getElementById('btn-disk').addEventListener('click', () => send('disk_clean'));
  document.getElementById('btn-ram').addEventListener('click', () => send('trim_ram'));

  window.addEventListener('keydown', (e) => {
    if (e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      if (e.key === '1' || e.key === '2' || e.key === '3' || e.key === '4') {
        e.preventDefault();
        send('switch:' + e.key);
      }
    }
  });

  window.__updateSidebar = function(state) {
    if (!state) return;
    const apps = ['zalo', 'youtube', 'messenger', 'facebook'];
    apps.forEach((app, i) => {
      const btn = document.querySelector('.tab-btn[data-app="' + app + '"]');
      if (!btn) return;
      const loaded = !!state.loaded[i];
      const sleeping = !!state.sleeping[i];
      const audio = !!state.audio[i];
      const unread = state.unread[i] || 0;
      const active = state.active === i;

      btn.classList.toggle('active', active);
      btn.classList.toggle('unloaded', !loaded);
      btn.classList.toggle('sleeping', loaded && sleeping);

      const badge = document.getElementById('badge-' + app);
      if (badge) {
        if (unread > 0) {
          badge.textContent = unread > 99 ? '99+' : String(unread);
          badge.classList.add('show');
        } else {
          badge.classList.remove('show');
        }
      }

      const dot = document.getElementById('dot-' + app);
      if (dot) {
        dot.className = 'dot';
        if (audio) dot.classList.add('audio');
        else if (loaded && sleeping) dot.classList.add('sleeping');
        else if (loaded) dot.classList.add('loaded');
      }
    });

    const muteBtn = document.getElementById('btn-mute');
    const volOn = document.getElementById('icon-vol-on');
    const volOff = document.getElementById('icon-vol-off');
    if (muteBtn && volOn && volOff) {
      muteBtn.classList.toggle('warn', !!state.activeMuted);
      volOn.style.display = state.activeMuted ? 'none' : 'block';
      volOff.style.display = state.activeMuted ? 'block' : 'none';
    }

    const shieldBtn = document.getElementById('btn-adblock');
    if (shieldBtn && typeof state.adblock === 'boolean') {
      shieldBtn.classList.toggle('shield-on', state.adblock);
      const count = state.blocked || 0;
      shieldBtn.title = state.adblock
        ? 'Chặn quảng cáo: ĐANG BẬT (Đã chặn ' + count + ' quảng cáo/tracker) • Bấm để tắt'
        : 'Chặn quảng cáo: ĐANG TẮT • Bấm để bật lại';
    }

    const ramBtn = document.getElementById('btn-ram');
    if (ramBtn && typeof state.ramMb === 'number') {
      ramBtn.textContent = Math.round(state.ramMb) + 'M';
      ramBtn.title = 'Đang dùng ' + state.ramMb.toFixed(0) + ' MB • Bấm để giải phóng RAM ngay';
    }
  };
})();
</script>
</body>
</html>
"##;
