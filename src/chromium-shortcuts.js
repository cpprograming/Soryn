window.addEventListener('keydown', event => {
  if (!event.isTrusted || event.repeat || event.isComposing || event.defaultPrevented || !window.chrome?.webview) return;
  if (window.sorynNative && event.ctrlKey && !event.altKey && !event.metaKey) {
    const command = event.shiftKey && event.code === 'KeyT' ? 'reopen-tab'
      : !event.shiftKey && event.code === 'KeyW' ? 'close-tab' : undefined;
    if (command) {
      event.preventDefault();
      window.chrome.webview.postMessage(command);
      return;
    }
  }
  const shortcut = event.ctrlKey && !event.altKey && !event.shiftKey && event.code === 'KeyL';
  const target = event.composedPath()[0];
  const interactive = !(target instanceof HTMLElement) || target.isContentEditable ||
    !!target.closest('input, textarea, select, button, summary, audio, video, [role], [tabindex]');
  const space = event.code === 'Space' && !event.ctrlKey && !event.altKey &&
    !event.metaKey && !event.shiftKey && !interactive;
  const tabs = window.sorynNative && event.code === 'Tab' && !event.ctrlKey && !event.altKey &&
    !event.metaKey && !event.shiftKey && !interactive;
  if (shortcut || space || tabs) {
    event.preventDefault();
    window.chrome.webview.postMessage(tabs ? 'focus-tabs' : 'focus-field');
  }
});

if (window.sorynNative && window === window.top) {
  const actions = [
    ['Zurück', 'back', -104, 0],
    ['Alle Tabs', 'focus-tabs', 0, -64],
    ['Vor', 'forward', 104, 0],
    ['Suchen', 'focus-field', 0, 64],
  ];
  const linkActions = [
    actions[0],
    ['Neuer Tab', 'wheel-tab', 0, -64],
    ['Für später', 'wheel-save', 104, 0],
    ['Vorschau', 'preview', 0, 64],
  ];
  let gesture;
  let preview;
  const closePreview = () => {
    preview?.remove();
    preview = undefined;
  };
  let suppressMenu = false;
  const closeWheel = () => {
    if (!gesture) return;
    clearTimeout(gesture.timer);
    gesture.host?.remove();
    gesture = undefined;
  };
  window.addEventListener('pointerdown', event => {
    if (!event.isTrusted || event.button !== 2 || event.shiftKey) return;
    closeWheel();
    closePreview();
    suppressMenu = false;
    const anchor = event.composedPath().find(node => node instanceof HTMLAnchorElement && node.hasAttribute('href'));
    const link = anchor && /^https?:/.test(anchor.href)
      ? {url: anchor.href, title: anchor.textContent.trim().slice(0, 160)}
      : undefined;
    const state = {x: event.clientX, y: event.clientY, link, actions: link ? linkActions : actions};
    gesture = state;
    state.timer = setTimeout(() => {
      if (gesture !== state) return;
      const host = document.createElement('div');
      const x = Math.max(164, Math.min(innerWidth - 164, state.x));
      const y = Math.max(103, Math.min(innerHeight - 103, state.y));
      host.style.cssText = `all:initial;position:fixed;left:${x}px;top:${y}px;z-index:2147483647;pointer-events:none`;
      const shadow = host.attachShadow({mode: 'closed'});
      state.labels = state.actions.map(([label, , left, top]) => {
        const node = document.createElement('span');
        node.style.cssText = `position:absolute;left:${left}px;top:${top}px;transform:translate(-50%,-50%);white-space:nowrap;border:1px solid #d779a9;border-radius:20px;padding:10px 15px;background:#402645;color:#ffeff5;font:600 14px system-ui`;
        node.textContent = label;
        shadow.append(node);
        return node;
      });
      state.host = host;
      document.documentElement.append(host);
    }, 240);
  }, true);
  window.addEventListener('pointermove', event => {
    if (!event.isTrusted || !gesture?.host) return;
    const dx = event.clientX - gesture.x;
    const dy = event.clientY - gesture.y;
    gesture.selection = Math.hypot(dx, dy) < 32 ? undefined
      : Math.abs(dx) > Math.abs(dy) ? (dx < 0 ? 0 : 2) : (dy < 0 ? 1 : 3);
    gesture.labels.forEach((node, index) => {
      const selected = index === gesture.selection;
      node.style.background = selected ? '#ff877e' : '#402645';
      node.style.color = selected ? '#250e29' : '#ffeff5';
    });
  }, true);
  window.addEventListener('pointerup', event => {
    if (!event.isTrusted || event.button !== 2 || !gesture) return;
    suppressMenu = !!gesture.host;
    const {link, selection} = gesture;
    const action = gesture.actions[selection]?.[1];
    closeWheel();
    if (action === 'preview') {
      preview = document.createElement('div');
      preview.style.cssText = 'all:initial;position:fixed;left:50%;bottom:32px;transform:translateX(-50%);z-index:2147483647;pointer-events:none';
      const card = document.createElement('div');
      card.style.cssText = 'width:min(560px,85vw);overflow-wrap:anywhere;padding:16px;border:1px solid #d779a9;border-radius:14px;background:#402645;color:#ffeff5;font:14px system-ui;box-shadow:0 12px 30px #0008';
      const title = document.createElement('strong');
      title.textContent = link.title || 'Linkziel';
      const address = document.createElement('div');
      address.textContent = link.url;
      card.append(title, address);
      preview.attachShadow({mode: 'closed'}).append(card);
      document.documentElement.append(preview);
    } else if (action) {
      const message = action === 'wheel-tab' || action === 'wheel-save' ? action + ':' + link.url : action;
      window.chrome?.webview?.postMessage(message);
    }
  }, true);
  window.addEventListener('contextmenu', event => {
    if (suppressMenu || gesture?.host) {
      event.preventDefault();
      suppressMenu = false;
    }
  }, true);
  window.addEventListener('pointercancel', closeWheel, true);
  window.addEventListener('pointerdown', closePreview, true);
  window.addEventListener('blur', () => { closeWheel(); closePreview(); });
  window.addEventListener('keydown', event => {
    if (event.key === 'Escape') { closeWheel(); closePreview(); }
  }, true);
}

if (window === window.top) {
  let timer;
  let previous;
  window.addEventListener('scroll', () => {
    if (timer !== undefined) return;
    timer = setTimeout(() => {
      timer = undefined;
      const y = Math.max(0, Math.round(window.scrollY));
      if (y !== previous) {
        window.chrome?.webview?.postMessage('scroll:' + y);
        previous = y;
      }
    }, 250);
  }, {passive: true});
}
if (window === window.top) {
  let edited = false;
  let markers;
  let numbered = [];
  document.addEventListener('input', event => {
    const target = event.composedPath()[0];
    if (event.isTrusted && target instanceof HTMLElement &&
        (target.isContentEditable || target.matches('input:not([type=hidden]), textarea, select'))) {
      edited = true;
    }
  }, true);

  const hide = () => {
    markers?.remove();
    markers = undefined;
    numbered = [];
  };
  window.addEventListener('pointerdown', () => {
    if (window.sorynNative && markers) window.chrome?.webview?.postMessage('dismiss-field');
    hide();
  }, {passive: true});
  window.addEventListener('scroll', hide, {passive: true});
  const show = () => {
    hide();
    markers = document.createElement('div');
    markers.setAttribute('aria-hidden', 'true');
    markers.dataset.sorynHints = '';
    markers.style.cssText = 'position:fixed;inset:0;pointer-events:none;z-index:2147483647';
    for (const link of document.querySelectorAll('a[href]')) {
      if (!['http:', 'https:', 'file:'].includes(link.protocol)) continue;
      const rect = link.getBoundingClientRect();
      if (rect.height < 1 || rect.width < 1 || rect.right <= 0 ||
          rect.bottom <= 0 || rect.left >= innerWidth || rect.top >= innerHeight) continue;
      const x = Math.max(0, rect.left);
      const y = Math.max(0, rect.top);
      const hit = document.elementFromPoint(Math.min(innerWidth - 1, x + 1), Math.min(innerHeight - 1, y + 1));
      if (!hit || !link.contains(hit)) continue;
      const label = document.createElement('span');
      numbered.push(link);
      label.textContent = String(numbered.length);
      label.style.cssText = 'position:absolute;font:bold 12px system-ui;color:#172131;background:#ff877e;border:1px solid #7f394c;border-radius:4px;padding:1px 4px;box-shadow:0 1px 2px #0005';
      label.style.left = x + 'px';
      label.style.top = y + 'px';
      markers.append(label);
      if (numbered.length === 30) break;
    }
    if (numbered.length) document.documentElement.append(markers);
  };

  window.sorynAccess = action => {
    if (action === 'safe-to-leave') {
      return !edited && ![...document.querySelectorAll('audio,video')].some(media => !media.paused && !media.ended);
    }
    if (action === 'show') show();
    else if (action === 'hide') hide();
    else if (typeof action === 'number') {
      const link = numbered[action - 1];
      hide();
      if (link?.isConnected) link.click();
    }
  };
}
