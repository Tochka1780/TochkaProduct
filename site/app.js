(() => {
  const fmtInt = (n) => Math.round(n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, " ");
  const fmtFloat = (v, d = 1) => v.toFixed(d).replace(".", ",");

  // ---------- Subtle Drifting Starfield / Snow Canvas (Minced aesthetic) ----------
  const canvas = document.getElementById("snowCanvas");
  if (canvas && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    const ctx = canvas.getContext("2d");
    let w = 0;
    let h = 0;
    const count = 90;
    const flakes = [];

    const resize = () => {
      w = canvas.width = window.innerWidth;
      h = canvas.height = window.innerHeight;
    };
    resize();
    window.addEventListener("resize", resize);

    for (let i = 0; i < count; i++) {
      flakes.push({
        x: Math.random() * w,
        y: Math.random() * h,
        r: Math.random() * 1.4 + 0.4,
        vy: Math.random() * 0.38 + 0.12,
        vx: (Math.random() - 0.5) * 0.18,
        a: Math.random() * 0.5 + 0.18,
      });
    }

    const tick = () => {
      ctx.clearRect(0, 0, w, h);
      for (const f of flakes) {
        f.x += f.vx;
        f.y += f.vy;
        if (f.y > h + 4) {
          f.y = -4;
          f.x = Math.random() * w;
        }
        if (f.x < -4) f.x = w + 4;
        if (f.x > w + 4) f.x = -4;
        ctx.fillStyle = `rgba(255,255,255,${f.a.toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(f.x, f.y, f.r, 0, Math.PI * 2);
        ctx.fill();
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  // ---------- Populate Tiled Background Mosaics ----------
  const TILE_CLASSES = [
    "mosaic-tile--orange",
    "mosaic-tile--terra",
    "mosaic-tile--slate",
    "mosaic-tile--cream",
    "mosaic-tile--lime",
    "mosaic-tile--sage",
    "mosaic-tile--rose",
    "",
  ];
  const fillMosaic = (id, count) => {
    const el = document.getElementById(id);
    if (!el) return;
    let html = "";
    for (let i = 0; i < count; i++) {
      const cls = TILE_CLASSES[(i * 7 + (i % 3) * 5) % TILE_CLASSES.length];
      html += `<div class="mosaic-tile ${cls}"></div>`;
    }
    el.innerHTML = html;
  };
  fillMosaic("heroMosaic", 45);
  fillMosaic("ctaMosaic", 32);

  // ---------- Scroll Reveal Observer ----------
  const revealEls = document.querySelectorAll("[data-reveal]");
  if ("IntersectionObserver" in window) {
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (entry.isIntersecting) {
            entry.target.classList.add("is-in");
            io.unobserve(entry.target);
          }
        });
      },
      { threshold: 0.12 }
    );
    revealEls.forEach((el) => io.observe(el));
  } else {
    revealEls.forEach((el) => el.classList.add("is-in"));
  }

  // ---------- Mobile Menu ----------
  const navToggle = document.getElementById("navToggle");
  const mobileMenu = document.getElementById("mobileMenu");
  if (navToggle && mobileMenu) {
    navToggle.addEventListener("click", () => {
      const open = mobileMenu.classList.toggle("is-open");
      navToggle.setAttribute("aria-expanded", String(open));
    });
    mobileMenu.querySelectorAll("a").forEach((a) => {
      a.addEventListener("click", () => {
        mobileMenu.classList.remove("is-open");
        navToggle.setAttribute("aria-expanded", "false");
      });
    });
  }

  // ---------- App Preview Tab Switching ----------
  const appTabs = document.querySelectorAll("[data-app-tab]");
  const appPanels = document.querySelectorAll("[data-app-panel]");
  const switchAppTab = (target) => {
    appTabs.forEach((t) => {
      const active = t.dataset.appTab === target;
      t.classList.toggle("is-active", active);
      t.setAttribute("aria-selected", String(active));
    });
    appPanels.forEach((p) => {
      p.classList.toggle("is-active", p.dataset.appPanel === target);
    });
  };
  appTabs.forEach((tab) => {
    tab.addEventListener("click", () => switchAppTab(tab.dataset.appTab));
  });
  document.querySelectorAll("[data-jump-tab]").forEach((el) => {
    el.addEventListener("click", () => switchAppTab(el.dataset.jumpTab));
  });

  // ---------- Interactive Lots Table & Price Chart ----------
  const LOTS = [
    {
      id: "atom",
      name: "Атом",
      sub: "Особый · +10",
      category: "Артефакт · Пузырь",
      buyout: 6850000,
      target: 8100000,
      liq: 74,
      soldPerDay: 4.8,
      series: [["Пн", 7920000], ["Вт", 8150000], ["Ср", 7840000], ["Чт", 8050000], ["Пт", 8320000], ["Сб", 8190000], ["Вс", 8080000]],
    },
    {
      id: "oskolok",
      name: "Осколок",
      sub: "Особый · +15",
      category: "Артефакт · Пузырь",
      buyout: 4180000,
      target: 5150000,
      liq: 86,
      soldPerDay: 6.3,
      series: [["Пн", 4950000], ["Вт", 5080000], ["Ср", 5220000], ["Чт", 5140000], ["Пт", 5020000], ["Сб", 5280000], ["Вс", 5170000]],
    },
    {
      id: "prisma",
      name: "Призма",
      sub: "Особый · +10",
      category: "Артефакт · Пузырь",
      buyout: 5600000,
      target: 6550000,
      liq: 61,
      soldPerDay: 3.1,
      series: [["Пн", 6480000], ["Вт", 6390000], ["Ср", 6610000], ["Чт", 6720000], ["Пт", 6500000], ["Сб", 6580000], ["Вс", 6540000]],
    },
    {
      id: "spiral",
      name: "Спираль",
      sub: "Редкий · +5",
      category: "Артефакт · Пузырь",
      buyout: 1920000,
      target: 2450000,
      liq: 79,
      soldPerDay: 5.5,
      series: [["Пн", 2320000], ["Вт", 2410000], ["Ср", 2380000], ["Чт", 2490000], ["Пт", 2560000], ["Сб", 2440000], ["Вс", 2460000]],
    },
    {
      id: "braslet",
      name: "Браслет",
      sub: "Необычный · +0",
      category: "Артефакт · Трамплин",
      buyout: 1240000,
      target: 1580000,
      liq: 92,
      soldPerDay: 9.4,
      series: [["Пн", 1540000], ["Вт", 1590000], ["Ср", 1620000], ["Чт", 1560000], ["Пт", 1510000], ["Сб", 1600000], ["Вс", 1580000]],
    },
    {
      id: "mamybusi",
      name: "Мамины бусы",
      sub: "Редкий · +10",
      category: "Артефакт · Жарка",
      buyout: 3150000,
      target: 3820000,
      liq: 44,
      soldPerDay: 2.2,
      series: [["Пн", 3740000], ["Вт", 3880000], ["Ср", 3920000], ["Чт", 3790000], ["Пт", 3710000], ["Сб", 3850000], ["Вс", 3810000]],
    },
  ].map((lot) => {
    const profit = Math.round(lot.target * 0.95) - lot.buyout;
    return { ...lot, profit, pct: (profit / lot.buyout) * 100 };
  });

  let selectedLotId = LOTS[0].id;
  const tbody = document.getElementById("lotsTbody");
  const lotSearch = document.getElementById("lotSearch");
  const lotCount = document.getElementById("lotCount");

  function renderLotsTable() {
    if (!tbody) return;
    const q = (lotSearch?.value || "").trim().toLowerCase();
    const visible = LOTS.filter((l) => !q || `${l.name} ${l.sub} ${l.category}`.toLowerCase().includes(q));
    if (lotCount) {
      const n = visible.length;
      const word = n % 10 === 1 && n % 100 !== 11 ? "лот" : n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 10 || n % 100 >= 20) ? "лота" : "лотов";
      lotCount.textContent = `${n} ${word}`;
    }
    if (!visible.some((l) => l.id === selectedLotId) && visible.length) selectedLotId = visible[0].id;
    tbody.innerHTML = visible
      .map(
        (l) => `
      <tr data-lot-id="${l.id}" class="${l.id === selectedLotId ? "is-selected" : ""}">
        <td class="item-name">${l.name}<span class="lot-sub">${l.sub}</span></td>
        <td class="num">${fmtInt(l.buyout)}</td>
        <td class="num">${fmtInt(l.target)}</td>
        <td class="num ${l.profit >= 0 ? "profit-pos" : "profit-neg"}">${l.profit >= 0 ? "+" : ""}${fmtInt(l.profit)}</td>
        <td class="num">${l.liq}</td>
      </tr>`
      )
      .join("");
    tbody.querySelectorAll("tr").forEach((tr) => {
      tr.addEventListener("click", () => {
        selectedLotId = tr.dataset.lotId;
        renderLotsTable();
        renderDetail();
      });
    });
  }

  function catmullRomPath(pts) {
    if (pts.length < 2) return "";
    let d = `M ${pts[0].x.toFixed(1)} ${pts[0].y.toFixed(1)}`;
    for (let i = 0; i < pts.length - 1; i++) {
      const p0 = pts[i === 0 ? 0 : i - 1];
      const p1 = pts[i];
      const p2 = pts[i + 1];
      const p3 = pts[i + 2 < pts.length ? i + 2 : pts.length - 1];
      d += ` C ${(p1.x + (p2.x - p0.x) / 6).toFixed(1)} ${(p1.y + (p2.y - p0.y) / 6).toFixed(1)}, ${(p2.x - (p3.x - p1.x) / 6).toFixed(1)} ${(p2.y - (p3.y - p1.y) / 6).toFixed(1)}, ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
    }
    return d;
  }

  function renderDetail() {
    const lot = LOTS.find((l) => l.id === selectedLotId) || LOTS[0];
    document.getElementById("detailName").textContent = `${lot.name} (${lot.sub})`;
    document.getElementById("detailCat").textContent = lot.category;
    document.getElementById("detailMeta").textContent = `Ликв. ${lot.liq}`;
    document.getElementById("detailBuyout").textContent = fmtInt(lot.buyout);
    document.getElementById("detailProfit").textContent = `+${fmtInt(lot.profit)}`;
    document.getElementById("detailPct").textContent = `+${fmtFloat(lot.pct, 1)}%`;
    document.getElementById("detailSold").textContent = `${fmtFloat(lot.soldPerDay, 1)} шт/день`;

    const vals = lot.series.map((s) => s[1]);
    const minV = Math.min(...vals);
    const maxV = Math.max(...vals);
    document.getElementById("chartMin").textContent = `Мин ${fmtInt(minV)}`;
    document.getElementById("chartMax").textContent = `Макс ${fmtInt(maxV)}`;

    const svg = document.getElementById("priceChart");
    const tooltip = document.getElementById("chartTooltip");
    const ttPrice = document.getElementById("ttPrice");
    const ttDate = document.getElementById("ttDate");

    const W = 380;
    const H = 176;
    const padL = 48;
    const padR = 12;
    const padT = 14;
    const padB = 24;
    const plotW = W - padL - padR;
    const plotH = H - padT - padB;
    const yMin = Math.min(minV, lot.buyout) * 0.96;
    const yMax = Math.max(maxV, lot.target) * 1.03;
    const yOf = (v) => padT + plotH - ((v - yMin) / Math.max(1, yMax - yMin)) * plotH;
    const xOf = (i) => padL + (i / (lot.series.length - 1)) * plotW;
    const pts = lot.series.map(([label, v], i) => ({ x: xOf(i), y: yOf(v), label, v }));
    const lineD = catmullRomPath(pts);
    const areaD = `${lineD} L ${pts[pts.length - 1].x.toFixed(1)} ${(padT + plotH).toFixed(1)} L ${pts[0].x.toFixed(1)} ${(padT + plotH).toFixed(1)} Z`;

    const grid = [0, 0.5, 1]
      .map((f) => {
        const y = padT + f * plotH;
        const val = yMax - f * (yMax - yMin);
        return `<line x1="${padL}" y1="${y.toFixed(1)}" x2="${W - padR}" y2="${y.toFixed(1)}" stroke="rgba(255,255,255,0.06)" />
          <text x="${padL - 8}" y="${(y + 3).toFixed(1)}" text-anchor="end" fill="#7e8085" font-size="10">${(val / 1e6).toFixed(1)}M</text>`;
      })
      .join("");
    const xLbls = [0, 3, pts.length - 1]
      .map((i) => `<text x="${pts[i].x.toFixed(1)}" y="${H - 6}" text-anchor="middle" fill="#7e8085" font-size="10">${pts[i].label}</text>`)
      .join("");

    svg.innerHTML = `
      <defs>
        <linearGradient id="priceArea" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="#D97757" stop-opacity="0.28" />
          <stop offset="100%" stop-color="#D97757" stop-opacity="0" />
        </linearGradient>
      </defs>
      ${grid}
      <line x1="${padL}" y1="${yOf(lot.buyout).toFixed(1)}" x2="${W - padR}" y2="${yOf(lot.buyout).toFixed(1)}" stroke="rgba(255,255,255,0.3)" stroke-dasharray="4 4" />
      <path d="${areaD}" fill="url(#priceArea)" />
      <path d="${lineD}" fill="none" stroke="#D97757" stroke-width="2" stroke-linecap="round" />
      ${pts.map((p) => `<circle cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="2.5" fill="#0a0b0d" stroke="#D97757" stroke-width="1.5" />`).join("")}
      <line id="hoverGuide" x1="0" y1="${padT}" x2="0" y2="${padT + plotH}" stroke="rgba(255,255,255,0.22)" opacity="0" />
      <circle id="hoverDot" cx="0" cy="0" r="4" fill="#fff" stroke="#D97757" stroke-width="1.5" opacity="0" />
      ${xLbls}
    `;

    const guide = svg.querySelector("#hoverGuide");
    const dot = svg.querySelector("#hoverDot");
    const box = document.getElementById("chartBox");
    svg.onmousemove = (ev) => {
      const rect = svg.getBoundingClientRect();
      const relX = ((ev.clientX - rect.left) / rect.width) * W;
      let nearest = pts[0];
      for (const p of pts) if (Math.abs(relX - p.x) < Math.abs(relX - nearest.x)) nearest = p;
      guide.setAttribute("x1", nearest.x);
      guide.setAttribute("x2", nearest.x);
      guide.setAttribute("opacity", "1");
      dot.setAttribute("cx", nearest.x);
      dot.setAttribute("cy", nearest.y);
      dot.setAttribute("opacity", "1");
      ttPrice.textContent = fmtInt(nearest.v);
      ttDate.textContent = nearest.label;
      tooltip.style.left = `${Math.min(Math.max(10, (nearest.x / W) * box.clientWidth - 40), box.clientWidth - 104)}px`;
      tooltip.classList.add("is-visible");
    };
    svg.onmouseleave = () => {
      guide.setAttribute("opacity", "0");
      dot.setAttribute("opacity", "0");
      tooltip.classList.remove("is-visible");
    };
  }
  if (lotSearch) lotSearch.addEventListener("input", renderLotsTable);
  renderLotsTable();
  renderDetail();

  // ---------- Drag-to-Compare Crosshair Slider ----------
  const compareBox = document.getElementById("compareBox");
  const compareOverlay = document.getElementById("compareOverlay");
  const compareDivider = document.getElementById("compareDivider");
  let comparePct = 50;
  let dragging = false;

  const setCompare = (pct) => {
    comparePct = Math.max(5, Math.min(95, pct));
    compareOverlay.style.clipPath = `inset(0 ${100 - comparePct}% 0 0)`;
    compareDivider.style.left = `${comparePct}%`;
    compareDivider.setAttribute("aria-valuenow", String(Math.round(comparePct)));
  };
  if (compareBox && compareDivider) {
    const move = (clientX) => {
      const r = compareBox.getBoundingClientRect();
      setCompare(((clientX - r.left) / r.width) * 100);
    };
    compareBox.addEventListener("pointerdown", (e) => {
      dragging = true;
      compareBox.setPointerCapture(e.pointerId);
      move(e.clientX);
    });
    compareBox.addEventListener("pointermove", (e) => {
      if (dragging) move(e.clientX);
    });
    compareBox.addEventListener("pointerup", () => (dragging = false));
    compareDivider.addEventListener("keydown", (e) => {
      if (e.key === "ArrowLeft") setCompare(comparePct - 4);
      if (e.key === "ArrowRight") setCompare(comparePct + 4);
    });
    setCompare(54);
  }

  // ---------- Live Crosshair Preview SVG ----------
  const chState = { style: "cross", color: "#c3fd2d", len: 12, gap: 5 };
  function renderCrosshair() {
    const svg = document.getElementById("chPreview");
    if (!svg) return;
    const cx = 90;
    const cy = 90;
    const { style, color, len, gap } = chState;
    const thick = 2.4;
    const parts = [];
    const line = (x1, y1, x2, y2) => {
      parts.push(`<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="rgba(10,11,13,0.85)" stroke-width="${thick + 2.4}" stroke-linecap="square" />`);
      parts.push(`<line x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}" stroke="${color}" stroke-width="${thick}" stroke-linecap="square" />`);
    };
    if (style === "cross" || style === "crossdot") {
      line(cx - gap - len, cy, cx - gap, cy);
      line(cx + gap, cy, cx + gap + len, cy);
      line(cx, cy - gap - len, cx, cy - gap);
      line(cx, cy + gap, cx, cy + gap + len);
    }
    if (style === "tshape") {
      line(cx - gap - len, cy, cx - gap, cy);
      line(cx + gap, cy, cx + gap + len, cy);
      line(cx, cy + gap, cx, cy + gap + len);
    }
    if (style === "circle") {
      const r = gap + len * 0.8;
      parts.push(`<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="rgba(10,11,13,0.85)" stroke-width="${thick + 2.4}" />`);
      parts.push(`<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${color}" stroke-width="${thick}" />`);
    }
    if (style === "dot" || style === "crossdot" || style === "circle") {
      parts.push(`<circle cx="${cx}" cy="${cy}" r="3.4" fill="rgba(10,11,13,0.85)" />`);
      parts.push(`<circle cx="${cx}" cy="${cy}" r="2.2" fill="${color}" />`);
    }
    svg.innerHTML = parts.join("");
  }
  document.querySelectorAll("[data-ch-style]").forEach((btn) => {
    btn.addEventListener("click", () => {
      chState.style = btn.dataset.chStyle;
      document.querySelectorAll("[data-ch-style]").forEach((b) => b.classList.toggle("is-active", b === btn));
      renderCrosshair();
    });
  });
  document.querySelectorAll("[data-ch-color]").forEach((btn) => {
    btn.addEventListener("click", () => {
      chState.color = btn.dataset.chColor;
      document.querySelectorAll("[data-ch-color]").forEach((b) => b.classList.toggle("is-active", b === btn));
      renderCrosshair();
    });
  });
  document.querySelectorAll("[data-ch-bg]").forEach((btn) => {
    btn.addEventListener("click", () => {
      compareBox.dataset.bg = btn.dataset.chBg;
      document.querySelectorAll("[data-ch-bg]").forEach((b) => b.classList.toggle("is-active", b === btn));
    });
  });
  document.getElementById("chLen")?.addEventListener("input", (e) => {
    chState.len = Number(e.target.value);
    renderCrosshair();
  });
  document.getElementById("chGap")?.addEventListener("input", (e) => {
    chState.gap = Number(e.target.value);
    renderCrosshair();
  });
  renderCrosshair();

  // ---------- Upgrade Calculator (exact constants from skia_ui/src/tools.rs) ----------
  const ARMOR_LEVELS = [
    null,
    { chance: 1.0, parts: 1, tools: 1 },
    { chance: 1.0, parts: 2, tools: 1 },
    { chance: 1.0, parts: 3, tools: 1 },
    { chance: 0.5, parts: 4, tools: 1 },
    { chance: 0.45, parts: 5, tools: 1 },
    { chance: 0.4, parts: 10, tools: 1 },
    { chance: 0.3, parts: 15, tools: 1 },
    { chance: 0.25, parts: 20, tools: 1 },
    { chance: 0.2, parts: 25, tools: 1 },
    { chance: 0.1, parts: 30, tools: 1 },
    { chance: 0.07, parts: 35, tools: 1 },
    { chance: 0.05, parts: 40, tools: 2 },
    { chance: 0.039, parts: 50, tools: 2 },
    { chance: 0.025, parts: 60, tools: 2 },
    { chance: 0.019, parts: 70, tools: 2 },
  ];
  const ARTIFACT_LEVELS = [
    null,
    { chance: 0.5, energyMult: 1.0, supports: 1 },
    { chance: 0.167, energyMult: 1.04, supports: 1 },
    { chance: 0.1, energyMult: 1.08, supports: 1 },
    { chance: 0.071, energyMult: 1.11, supports: 1 },
    { chance: 0.056, energyMult: 1.15, supports: 1 },
    { chance: 0.042, energyMult: 1.2, supports: 1 },
    { chance: 0.033, energyMult: 1.25, supports: 1 },
    { chance: 0.028, energyMult: 1.29, supports: 1 },
    { chance: 0.024, energyMult: 1.32, supports: 1 },
    { chance: 0.02, energyMult: 1.35, supports: 1 },
    { chance: 0.017, energyMult: 1.38, supports: 2 },
    { chance: 0.015, energyMult: 1.41, supports: 2 },
    { chance: 0.014, energyMult: 1.44, supports: 2 },
    { chance: 0.012, energyMult: 1.47, supports: 2 },
    { chance: 0.011, energyMult: 1.5, supports: 3 },
  ];

  let upgMode = "armor";
  let upgLevel = 10;
  const upgSlider = document.getElementById("upgLevel");
  const upgBars = document.getElementById("upgradeBars");

  function renderUpgrade() {
    const data = upgMode === "armor" ? ARMOR_LEVELS : ARTIFACT_LEVELS;
    const item = data[upgLevel];
    const maxChance = upgMode === "armor" ? 1.0 : 0.5;
    document.getElementById("upgLevelVal").textContent = `+${upgLevel}`;
    document.getElementById("upgChance").textContent = `${fmtFloat(item.chance * 100, 1)}%`;
    document.getElementById("upgAvg").textContent = fmtFloat(1 / item.chance, 1);

    if (upgMode === "armor") {
      document.getElementById("upgRes1Label").textContent = "Запчасти";
      document.getElementById("upgRes1Val").textContent = item.parts;
      document.getElementById("upgRes2Label").textContent = "Инструменты";
      document.getElementById("upgRes2Val").textContent = item.tools;
      document.getElementById("upgChartTitle").textContent = "Шанс заточки брони и оружия";
    } else {
      document.getElementById("upgRes1Label").textContent = "Множитель энергии";
      document.getElementById("upgRes1Val").textContent = `×${fmtFloat(item.energyMult, 2)}`;
      document.getElementById("upgRes2Label").textContent = "Поддержки";
      document.getElementById("upgRes2Val").textContent = item.supports;
      document.getElementById("upgChartTitle").textContent = "Шанс заточки артефакта";
    }

    upgBars.innerHTML = "";
    for (let lvl = 1; lvl <= 15; lvl++) {
      const ch = data[lvl].chance;
      const pctH = Math.max(4, (ch / maxChance) * 100);
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `u-bar${lvl === upgLevel ? " is-selected" : ""}`;
      btn.title = `+${lvl}: ${fmtFloat(ch * 100, 1)}%`;
      btn.innerHTML = `<span class="u-bar__col" style="height: ${pctH.toFixed(1)}%"></span><span class="u-bar__lvl">${lvl}</span>`;
      btn.addEventListener("click", () => {
        upgLevel = lvl;
        upgSlider.value = String(lvl);
        renderUpgrade();
      });
      upgBars.appendChild(btn);
    }
  }
  document.querySelectorAll("[data-upg-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      upgMode = btn.dataset.upgMode;
      document.querySelectorAll("[data-upg-mode]").forEach((b) => b.classList.toggle("is-active", b === btn));
      renderUpgrade();
    });
  });
  upgSlider?.addEventListener("input", () => {
    upgLevel = Number(upgSlider.value);
    renderUpgrade();
  });
  renderUpgrade();

  // ---------- FAQ Accordion ----------
  const faqItems = document.querySelectorAll(".faq-item");
  faqItems.forEach((item) => {
    const btn = item.querySelector(".faq-q");
    const panel = item.querySelector(".faq-a");
    if (item.classList.contains("is-open")) {
      panel.style.maxHeight = `${panel.scrollHeight}px`;
    }
    btn.addEventListener("click", () => {
      const willOpen = !item.classList.contains("is-open");
      faqItems.forEach((other) => {
        other.classList.remove("is-open");
        other.querySelector(".faq-q").setAttribute("aria-expanded", "false");
        other.querySelector(".faq-a").style.maxHeight = "0px";
      });
      if (willOpen) {
        item.classList.add("is-open");
        btn.setAttribute("aria-expanded", "true");
        panel.style.maxHeight = `${panel.scrollHeight}px`;
      }
    });
  });
})();
