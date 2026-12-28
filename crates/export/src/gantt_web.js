(() => {
  const data = JSON.parse(document.getElementById('data').textContent);
  const view = document.getElementById('view'), head = document.getElementById('head');
  const list = document.getElementById('list'), links = document.getElementById('links');
  const tip = document.getElementById('tip'), find = document.getElementById('find');
  const DAY = 864e5, ROW = 34, tasks = data.tasks, folded = new Set();
  let px = data.dayPx, chosen = null;
  const day = ms => new Date(ms).toISOString().slice(0, 10);
  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined) e.textContent = text;
    return e;
  };
  // 每条任务后面有没有下级，看紧跟着的那条是不是更深。
  const parent = tasks.map((t, i) => i + 1 < tasks.length && tasks[i + 1].depth > t.depth);
  const x = ms => (ms / DAY - data.minDay) * px;

  function visible() {
    const word = find.value.trim().toLowerCase();
    if (word) {
      return tasks.map((_, i) => i).filter(i =>
        (tasks[i].title + ' ' + tasks[i].who).toLowerCase().includes(word));
    }
    const out = [];
    let hide = Infinity;
    tasks.forEach((t, i) => {
      if (t.depth > hide) return;
      hide = Infinity;
      out.push(i);
      if (folded.has(i)) hide = t.depth;
    });
    return out;
  }

  function draw() {
    const width = Math.max(420, (data.maxDay - data.minDay) * px);
    const step = [1, 2, 7, 14, 28, 91, 182, 364].find(s => s * px >= 78) || 728;
    const time = head.querySelector('.time');
    time.style.width = width + 'px';
    time.replaceChildren();
    for (let d = data.minDay; d < data.maxDay; d += step) {
      const t = el('span', 'tick', day(d * DAY));
      t.style.left = (d - data.minDay) * px + 'px';
      time.append(t);
    }
    const rows = visible(), at = new Map();
    list.replaceChildren(...rows.map((i, n) => {
      const t = tasks[i], row = el('div', 'row');
      at.set(t.id, n);
      row.dataset.i = i;
      row.classList.toggle('sum', t.summary);
      row.classList.toggle('done', t.progress >= 1);
      row.classList.toggle('on', chosen === t.id);
      const names = el('div', 'names'), title = el('span');
      title.style.paddingLeft = 8 + Math.min(t.depth, 8) * 14 + 'px';
      const fold = el('button', 'fold', parent[i] ? (folded.has(i) ? '▸' : '▾') : '');
      if (parent[i]) fold.setAttribute('aria-expanded', String(!folded.has(i)));
      title.append(fold, t.title);
      names.append(title, el('span', '', day(t.start).slice(5) + '–' + day(t.end).slice(5)),
        el('span', '', Math.round(t.progress * 100) + '%'));
      const lane = el('div', 'time'), bar = el('div', 'bar'), done = el('i');
      lane.style.width = width + 'px';
      const wide = Math.max(6, x(t.end) - x(t.start));
      bar.style.left = x(t.start) + 'px';
      bar.style.width = wide + 'px';
      done.style.width = t.progress * 100 + '%';
      bar.append(done);
      const who = el('span', 'who', t.who);
      who.style.left = x(t.start) + wide + 'px';
      lane.append(bar, who);
      row.append(names, lane);
      return row;
    }));
    const left = head.querySelector('.names').offsetWidth;
    links.setAttribute('width', left + width);
    links.setAttribute('height', (rows.length + 1) * ROW);
    links.replaceChildren();
    const byId = new Map(tasks.map(t => [t.id, t]));
    for (const i of rows) {
      const to = tasks[i];
      for (const [id, kind] of to.after) {
        const from = byId.get(id);
        if (!from || !at.has(id)) continue;
        const a = left + x(kind[0] === 'S' ? from.start : from.end);
        const b = left + x(kind[1] === 'F' ? to.end : to.start);
        const y1 = (at.get(id) + 1.5) * ROW, y2 = (at.get(to.id) + 1.5) * ROW;
        const mid = Math.max(a + 10, (a + b) / 2);
        const p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
        p.setAttribute('d', `M${a} ${y1}H${mid}V${y2}H${b}m-5 -4l5 4l-5 4`);
        if (chosen === id || chosen === to.id) p.setAttribute('class', 'on');
        links.append(p);
      }
    }
  }

  const rowOf = e => e.target.closest && e.target.closest('.row');
  list.addEventListener('click', e => {
    const row = rowOf(e);
    if (!row) return;
    const i = +row.dataset.i;
    if (e.target.closest('.fold') && parent[i]) {
      folded.has(i) ? folded.delete(i) : folded.add(i);
    } else {
      chosen = chosen === tasks[i].id ? null : tasks[i].id;
    }
    draw();
  });
  list.addEventListener('mousemove', e => {
    const row = rowOf(e);
    if (!row) return;
    const t = tasks[+row.dataset.i];
    tip.textContent = [t.title, day(t.start) + ' – ' + day(t.end),
      Math.round(t.progress * 100) + '%', t.who].filter(Boolean).join('\n');
    tip.style.display = 'block';
    tip.style.left = Math.min(e.clientX + 14, innerWidth - tip.offsetWidth - 8) + 'px';
    tip.style.top = Math.min(e.clientY + 14, innerHeight - tip.offsetHeight - 8) + 'px';
  });
  list.addEventListener('mouseleave', () => { tip.style.display = 'none'; });
  const zoom = by => {
    const wide = head.querySelector('.names').offsetWidth;
    const middle = (view.scrollLeft + (view.clientWidth - wide) / 2) / px;
    px = Math.min(120, Math.max(0.5, px * by));
    draw();
    view.scrollLeft = middle * px - (view.clientWidth - wide) / 2;
  };
  document.getElementById('in').onclick = () => zoom(1.5);
  document.getElementById('out').onclick = () => zoom(1 / 1.5);
  document.getElementById('open').onclick = () => { folded.clear(); draw(); };
  document.getElementById('close').onclick = () => {
    parent.forEach((p, i) => { if (p) folded.add(i); });
    draw();
  };
  find.oninput = draw;
  draw();
})();
