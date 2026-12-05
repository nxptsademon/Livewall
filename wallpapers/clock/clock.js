// Updates the clock exactly at each minute boundary: no per-frame work and
// no timers at all while LiveWall has the wallpaper paused.
(() => {
  const timeEl = document.getElementById("time");
  const dateEl = document.getElementById("date");
  const timeFormat = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit" });
  const dateFormat = new Intl.DateTimeFormat(undefined, { weekday: "long", day: "numeric", month: "long" });
  let timer = null;

  const render = () => {
    const now = new Date();
    timeEl.textContent = timeFormat.format(now);
    timeEl.setAttribute("datetime", now.toISOString());
    dateEl.textContent = dateFormat.format(now);
  };

  const schedule = () => {
    clearTimeout(timer);
    const now = new Date();
    const delay = 60000 - (now.getSeconds() * 1000 + now.getMilliseconds()) + 20;
    timer = setTimeout(() => {
      render();
      schedule();
    }, delay);
  };

  const start = () => {
    render();
    schedule();
  };

  const stop = () => {
    clearTimeout(timer);
    timer = null;
  };

  if (window.livewall) {
    window.livewall.onState(({ playing }) => (playing ? start() : stop()));
    if (window.livewall.playing) start();
    else render();
  } else {
    start();
  }
})();
