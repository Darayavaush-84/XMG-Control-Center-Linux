// The unlit E20 sits in a 1536 × 1024 frame. Both lighting layers share
// that frame, so the holes and switches stay aligned at every scale.
const notebookPhoto = 'neo-15-e20.png';
const notebook = (() => {
  // Projected gaps between rows relative to the keyboard crop at (240,560).
  // Split the two rails that pass through the tall Enter and numpad keys.
  const rails = [
    [237, 25, 1040, 170],
    [210, 35.5, 1022, 185],
    [177, 47.5, 1002, 204],
    [142, 61.75, 976, 222],
    [104, 74.75, 952, 243],
    [66, 88.75, 925, 264],
    [26, 104.5, 896, 287],
  ];
  // Each pair gives x at the far and near end of one switch gap.
  // prettier-ignore
  const seams = [
    [274,242, 309,278, 344,314, 377,351, 411,386, 444,420, 479,455, 518,492, 554,530, 592,568, 632,607, 679,657, 716,701, 759,744, 802,787, 850,831, 891,876, 939,925, 990,976],
    [235,209, 272,246, 309,284, 348,323, 387,363, 428,405, 468,446, 509,487, 550,529, 593,572, 636,614, 680,660, 725,706, 828,804, 877,852, 924,903, 971,952],
    [221,194, 259,232, 297,272, 337,311, 378,347, 418,394, 459,436, 503,476, 545,524, 589,569, 636,614, 680,661, 726,705, 801,778, 848,824, 901,877, 948,925],
    [195,166, 233,202, 272,240, 312,285, 353,327, 396,365, 438,409, 481,457, 527,499, 571,548, 618,596, 668,647, 714,693, 776,749, 826,799, 873,850, 924,900],
    [138,108, 178,149, 217,188, 257,229, 297,270, 338,311, 383,356, 427,401, 472,447, 518,493, 566,541, 616,587, 696,673, 746,723, 796,771, 849,822, 899,870],
    [104,73, 144,111, 183,153, 224,195, 442,409, 492,461, 544,513, 623,594, 670,639, 721,692, 768,743, 818,793, 873,845],
  ];
  const point = (index, x) => {
    const [left, y0, right, y1] = rails[index];
    return x + ' ' + (y0 + ((y1 - y0) * (x - left)) / (right - left)).toFixed(1);
  };
  const tracks = rails.map(([left, , right], i) => {
    const line = (x1, x2) => 'M' + point(i, x1) + 'L' + point(i, x2);
    if (i === 3) return line(left, 705) + line(778, 925);
    if (i === 5) return line(left, 870);
    return line(left, right);
  });
  const gaps = seams
    .map((row, i) => {
      let path = '';
      for (let j = 0; j < row.length; j += 2)
        path += 'M' + point(i, row[j]) + 'L' + point(i + 1, row[j + 1]);
      return path;
    })
    .join('');
  const edge = (column) => rails.map((r, i) => (i ? 'L' : 'M') + point(i, r[column])).join('');

  // Positions of the perforations along the E20's front edge.
  // prettier-ignore
  const holes = [259,270,282,293,303,313,324,334,344,355,366,376,385,395,406,416,426,437,448,458,470,483,494,505,517,531,541,555,570,585,599];
  const dots = holes
    .map((x) => {
      const t = (x - 259) / 340;
      return 'M' + x + ' ' + (815.6 + 82 * t + 5.4 * t * t).toFixed(1) + 'h.1';
    })
    .join('');
  const spectrum = ['#ff474d', '#ffae22', '#f7f05d', '#39fa7c', '#2bdaff', '#3986ff', '#b561ff', '#ff4dd6']
    .map((color, i) => `<stop offset="${i / 7}" stop-color="${color}"/>`)
    .join('');
  return `<div class="notebook" aria-hidden="true">
  <img class="neoChassis" src="${notebookPhoto}" width="1536" height="1024" alt="" draggable="false">
  <svg class="neoLights" viewBox="0 0 1536 1024" preserveAspectRatio="xMidYMid meet" focusable="false">
    <defs>
      <linearGradient id="neo-keys" gradientUnits="userSpaceOnUse" x1="124" y1="50" x2="944" y2="264">${spectrum}</linearGradient>
      <linearGradient id="neo-rows" gradientUnits="userSpaceOnUse" x1="562" y1="82" x2="535" y2="207">${spectrum}</linearGradient>
      <linearGradient id="neo-front" gradientUnits="userSpaceOnUse" x1="258" y1="816" x2="600" y2="903">${spectrum}</linearGradient>
      <path id="neo-switches" d="${tracks.join('')}${edge(0)}${edge(2)}${gaps}"/>
      <path id="neo-dots" d="${dots}"/>
      <filter id="neo-spill" x="-10%" y="-25%" width="120%" height="150%" color-interpolation-filters="sRGB">
        <feGaussianBlur stdDeviation="5"/>
      </filter>
    </defs>
    <g transform="translate(240 560)" opacity="var(--keyLight)" fill="none" stroke="var(--keys)" stroke-linejoin="round">
      <g class="neoKeys">
        <use href="#neo-switches" stroke-width="8" opacity=".19" filter="url(#neo-spill)"/>
        <use href="#neo-switches" stroke-width="2.1" opacity=".72"/>
        <path d="${tracks.slice(1).join('')}" stroke-width="1.7" opacity=".72"/>
        <path d="${tracks.at(-1)}${edge(2)}" stroke-width="4" opacity=".92"/>
      </g>
    </g>
    <g opacity="var(--stripLight)" stroke="var(--strip)" fill="none" stroke-linecap="round">
      <g class="neoFront">
        <use href="#neo-dots" stroke-width="14" opacity=".68" filter="url(#neo-spill)"/>
        <use href="#neo-dots" stroke-width="7.5"/>
        <use href="#neo-dots" stroke-width="2.8" stroke="#fff" opacity=".64"/>
      </g>
    </g>
  </svg></div>`;
})();

// WebKit can lose a composited canvas when its page is detached. Each view
// owns an ordinary image. Only the resized PNG sources outlive the view.
function createNotebookRenderer() {
  const sources = [notebookPhoto];
  let ready;

  async function prepare() {
    // Halve in steps for smoother edges in the small preview.
    let input = new Image();
    input.src = notebookPhoto;
    await input.decode();
    for (const width of [768, 384]) {
      const canvas = document.createElement('canvas');
      canvas.width = width;
      canvas.height = (width * 2) / 3;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(input, 0, 0, width, canvas.height);
      const url = canvas.toDataURL('image/png');
      if (!url.startsWith('data:image/png')) return;
      sources.push(url);
      input = canvas;
    }
  }

  function fit() {
    // Navigation may have replaced the view while the original was decoding.
    const image = document.querySelector('.notebook .neoChassis');
    if (!image) return;
    const target = Math.min(image.clientWidth, image.clientHeight * 1.5) * window.devicePixelRatio;
    const index = target > 960 ? 0 : target > 480 ? 1 : 2;
    const src = sources[index] ?? sources.at(-1);
    if (image.getAttribute('src') !== src) image.src = src;
  }

  window.addEventListener('resize', fit);
  return {
    mount(art) {
      art.innerHTML = notebook;
      if (ready) fit();
      else {
        // The bundled image remains usable even if canvas export is unavailable.
        ready = prepare().then(fit, () => {});
      }
    },
    get ready() {
      return ready;
    },
  };
}
