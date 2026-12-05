(() => {
  if (window.livewall) return;
  const initial = __LIVEWALL_INITIAL__;
  const state = { playing: initial.playing, settings: initial.settings };
  const listeners = new Set();

  // requestAnimationFrame is gated so canvas/WebGL animations stop while paused.
  const nativeRaf = window.requestAnimationFrame.bind(window);
  const nativeCaf = window.cancelAnimationFrame.bind(window);
  const frames = new Map();
  let nextFrameId = 1;
  const schedule = (id, entry) => {
    entry.native = nativeRaf((time) => {
      frames.delete(id);
      entry.callback(time);
    });
  };
  window.requestAnimationFrame = (callback) => {
    const id = nextFrameId++;
    const entry = { callback, native: null };
    frames.set(id, entry);
    if (state.playing) schedule(id, entry);
    return id;
  };
  window.cancelAnimationFrame = (id) => {
    const entry = frames.get(id);
    if (!entry) return;
    if (entry.native !== null) nativeCaf(entry.native);
    frames.delete(id);
  };

  const pausedMedia = new WeakSet();
  const pausedAnimations = new WeakSet();

  const applyMedia = (element) => {
    const playback = state.settings.playback;
    element.muted = playback.muted;
    element.volume = Math.min(1, Math.max(0, playback.volume));
    element.playbackRate = playback.speed;
    if (playback.looping) element.loop = true;
    if (state.playing) {
      if (pausedMedia.has(element)) {
        pausedMedia.delete(element);
        element.play().catch(() => {});
      }
    } else if (!element.paused) {
      pausedMedia.add(element);
      element.pause();
    }
  };

  const applyStyle = () => {
    const root = document.documentElement;
    if (!root) return;
    const adjust = state.settings.adjustments;
    const filters = [];
    if (adjust.brightness !== 0) filters.push(`brightness(${Math.max(0, 1 + adjust.brightness)})`);
    if (adjust.contrast !== 1) filters.push(`contrast(${adjust.contrast})`);
    if (adjust.saturation !== 1) filters.push(`saturate(${adjust.saturation})`);
    if (adjust.blur > 0) filters.push(`blur(${adjust.blur}px)`);
    root.style.filter = filters.join(' ');
    root.style.opacity = String(adjust.opacity);
  };

  const applyAnimations = () => {
    if (typeof document.getAnimations !== 'function') return;
    for (const animation of document.getAnimations()) {
      if (state.playing) {
        if (pausedAnimations.has(animation)) {
          pausedAnimations.delete(animation);
          animation.play();
        }
      } else if (animation.playState === 'running') {
        pausedAnimations.add(animation);
        animation.pause();
      }
    }
  };

  const apply = () => {
    applyStyle();
    document.querySelectorAll('video, audio').forEach(applyMedia);
    applyAnimations();
    if (state.playing) {
      for (const [id, entry] of frames) if (entry.native === null) schedule(id, entry);
    }
    const detail = { playing: state.playing, settings: state.settings };
    for (const listener of listeners) {
      try {
        listener(detail);
      } catch (error) {
        console.error(error);
      }
    }
    window.dispatchEvent(new CustomEvent('livewall:state', { detail }));
  };

  window.livewall = Object.freeze({
    version: 1,
    get playing() {
      return state.playing;
    },
    get settings() {
      return state.settings;
    },
    onState(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  });

  Object.defineProperty(window, '__livewallUpdate', {
    value: (next) => {
      if (typeof next.playing === 'boolean') state.playing = next.playing;
      if (next.settings) state.settings = next.settings;
      apply();
    },
  });

  new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node instanceof HTMLMediaElement) applyMedia(node);
        else if (node.querySelectorAll) node.querySelectorAll('video, audio').forEach(applyMedia);
      }
    }
  }).observe(document, { childList: true, subtree: true });

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', apply);
  else apply();
})();
