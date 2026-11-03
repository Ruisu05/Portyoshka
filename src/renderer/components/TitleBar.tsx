import { useEffect, useState } from 'react';
import type { CSSProperties, MouseEvent as ReactMouseEvent } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { api } from '../api';

/// Same shape as `ResizeDirection` in @tauri-apps/api/window (not exported).
type ResizeDirection =
  | 'East'
  | 'North'
  | 'NorthEast'
  | 'NorthWest'
  | 'South'
  | 'SouthEast'
  | 'SouthWest'
  | 'West';

export function WindowControls() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    void api.getWindowMaximized().then((result) => {
      if (result.ok) {
        setMaximized(result.data);
      }
    });
    return api.onWindowStateChange(setMaximized);
  }, []);

  return (
    <div className="window-controls">
      <button className="wc-btn" title="Minimize" aria-label="Minimize" onClick={() => void api.minimizeWindow()}>
        <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2">
          <path d="M20 12H4" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
      <button
        className="wc-btn"
        title={maximized ? 'Restore' : 'Maximize'}
        aria-label={maximized ? 'Restore' : 'Maximize'}
        onClick={() => void api.toggleMaximizeWindow()}
      >
        {maximized ? (
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2">
            <rect x="7" y="7" width="10" height="10" rx="1" />
            <path d="M9 7V5a1 1 0 0 1 1-1h9a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-2" />
          </svg>
        ) : (
          <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2">
            <rect x="4" y="4" width="16" height="16" rx="2" />
          </svg>
        )}
      </button>
      <button
        className="wc-btn wc-btn-close"
        title="Close"
        aria-label="Close"
        onClick={() => void api.closeWindow()}
      >
        <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2">
          <path d="M6 18L18 6M6 6l12 12" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
    </div>
  );
}

// A decorationless GTK/WKWebView window has no OS resize border, so Linux and
// macOS need invisible grips that start a native resize drag. Windows already
// gets edge resizing from WebView2's non-client regions, so it renders none of
// these (they would only swallow clicks near the edges).
const IS_WINDOWS = /Windows NT/i.test(navigator.userAgent);
const EDGE = 5;
const CORNER = 10;

function gripStyle(style: CSSProperties): CSSProperties {
  return { position: 'fixed', zIndex: 9000, ...style };
}

const RESIZE_GRIPS: Array<{ direction: ResizeDirection; style: CSSProperties }> = [
  {
    direction: 'North',
    style: gripStyle({ top: 0, left: CORNER, right: CORNER, height: EDGE, cursor: 'ns-resize' }),
  },
  {
    direction: 'South',
    style: gripStyle({ bottom: 0, left: CORNER, right: CORNER, height: EDGE, cursor: 'ns-resize' }),
  },
  {
    direction: 'West',
    style: gripStyle({ top: CORNER, bottom: CORNER, left: 0, width: EDGE, cursor: 'ew-resize' }),
  },
  {
    direction: 'East',
    style: gripStyle({ top: CORNER, bottom: CORNER, right: 0, width: EDGE, cursor: 'ew-resize' }),
  },
  {
    direction: 'NorthWest',
    style: gripStyle({ top: 0, left: 0, width: CORNER, height: CORNER, cursor: 'nwse-resize' }),
  },
  {
    direction: 'NorthEast',
    style: gripStyle({ top: 0, right: 0, width: CORNER, height: CORNER, cursor: 'nesw-resize' }),
  },
  {
    direction: 'SouthWest',
    style: gripStyle({ bottom: 0, left: 0, width: CORNER, height: CORNER, cursor: 'nesw-resize' }),
  },
  {
    direction: 'SouthEast',
    style: gripStyle({ bottom: 0, right: 0, width: CORNER, height: CORNER, cursor: 'nwse-resize' }),
  },
];

export function WindowResizeHandles() {
  if (IS_WINDOWS) {
    return null;
  }
  const startResize = (event: ReactMouseEvent<HTMLDivElement>, direction: ResizeDirection) => {
    event.preventDefault();
    void getCurrentWindow().startResizeDragging(direction);
  };
  return (
    <>
      {RESIZE_GRIPS.map(({ direction, style }) => (
        <div
          key={direction}
          aria-hidden="true"
          style={style}
          onMouseDown={(event) => startResize(event, direction)}
        />
      ))}
    </>
  );
}
