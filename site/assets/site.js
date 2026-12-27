/* Pickup's page: a few small things on top of pages that work without this file. */
(function () {
  var d = document;
  if (!('IntersectionObserver' in window)) return;
  var calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  d.documentElement.classList.add('js');

  /* Pictures and cards arrive once, when you reach them. */
  var seen = new IntersectionObserver(function (entries) {
    entries.forEach(function (e) {
      if (!e.isIntersecting) return;
      e.target.classList.add('in');
      seen.unobserve(e.target);
    });
  }, { rootMargin: '0px 0px -10% 0px', threshold: 0.12 });
  d.querySelectorAll('.arrive, .pop, .drop, .rise, .rows-in').forEach(function (el) { seen.observe(el); });

  /* The picked phone swings again when you touch it. */
  var hang = d.querySelector('.hang');
  function swing() {
    if (!hang || calm) return;
    hang.classList.add('swung');
    hang.classList.remove('reswing');
    void hang.getBoundingClientRect();
    hang.classList.add('reswing');
  }
  if (hang) hang.addEventListener('pointerenter', swing);

  /* The window in the hero plays once when its top is in view, stops when it isn't, and can be played again. */
  var scene = d.querySelector('.scene');
  var again = d.querySelector('.again');
  if (scene && !calm) {
    var played = false;
    var play = function () {
      scene.classList.remove('play');
      void scene.offsetWidth;
      scene.classList.add('play');
    };
    new IntersectionObserver(function (entries) {
      var on = entries[0].isIntersecting;
      scene.classList.toggle('held', !on);
      if (on && !played) { played = true; play(); }
    }, { threshold: 0.9 }).observe(scene);
    scene.addEventListener('animationstart', function (e) { if (e.animationName === 'scene-call') swing(); });
    scene.addEventListener('animationend', function (e) { if (e.animationName === 'scene-code' && again) again.hidden = false; });
    if (again) again.addEventListener('click', function () { again.hidden = true; play(); });
  }

  /* Docs on a narrow screen: bring this page's name into view in the row of pages. */
  var row = d.querySelector('.rail-list');
  var here = row && row.querySelector('[aria-current]');
  if (here && row.scrollWidth > row.clientWidth) row.scrollLeft = here.offsetLeft - row.offsetLeft - 20;

  /* Docs: mark the section you are in. */
  var toc = d.querySelector('.toc');
  if (toc) {
    var links = [].slice.call(toc.querySelectorAll('a'));
    var mark = toc.querySelector('.toc-mark');
    var parts = links.map(function (a) { return d.getElementById(a.hash.slice(1)); });
    var now = -1, waiting = false;
    var update = function () {
      waiting = false;
      var i = 0;
      parts.forEach(function (p, j) { if (p && p.getBoundingClientRect().top < 140) i = j; });
      if (scrollY > 0 && innerHeight + scrollY >= d.documentElement.scrollHeight - 4) i = parts.length - 1;
      if (i === now) return;
      now = i;
      links.forEach(function (a, j) { if (j === i) a.setAttribute('aria-current', 'true'); else a.removeAttribute('aria-current'); });
      mark.style.transform = 'translateY(' + (links[i].offsetTop + (links[i].offsetHeight - 24) / 2) + 'px)';
    };
    addEventListener('scroll', function () { if (!waiting) { waiting = true; requestAnimationFrame(update); } }, { passive: true });
    addEventListener('resize', function () { now = -1; update(); });
    update();
  }
})();
