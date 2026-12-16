// Match src/palette.rs. Precompute readable shades for both PC schemes.
function setDesktopAccent(hex) {
  if (!/^#[0-9a-f]{6}$/i.test(hex)) return;
  document.documentElement.dataset.accent = hex;
  const style = document.documentElement.style;
  const accent = hex.slice(1).match(/../g).map(c => parseInt(c, 16));
  const black = [0, 0, 0], white = [255, 255, 255];
  const mix = (a, b, t) => a.map((v, i) => Math.round((v * (100 - t) + b[i] * t) / 100));
  function luminance(colour) {
    const [r, g, b] = colour.map(v => {
      v /= 255;
      return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
    });
    return .2126 * r + .7152 * g + .0722 * b;
  }
  const fill = luminance(accent) + .05;
  style.setProperty('--fill', hex);
  style.setProperty('--on-fill', fill / .05 > 1.05 / fill ? '#000000' : '#ffffff');
  style.setProperty('--tap', 'rgba(' + accent.join(',') + ',.18)');

  function palette(mode, canvas, ink, hover) {
    function readable(colour, background, ratio) {
      const base = luminance(background) + .05;
      for (let i = 0; i < 100; i += 2) {
        const candidate = mix(colour, ink, i);
        const relative = (luminance(candidate) + .05) / base;
        if (Math.max(relative, 1 / relative) >= ratio) return candidate;
      }
      return ink;
    }
    const css = colour => 'rgb(' + colour.join(',') + ')';
    const wave = [mix(accent, black, 18), accent, mix(accent, white, 28)]
      .map(colour => css(readable(colour, canvas, 3)));
    style.setProperty('--' + mode + '-accent', css(readable(accent, hover, 4.5)));
    style.setProperty('--' + mode + '-wave', wave[0] + ',' + wave[1] + ' 52%,' + wave[2]);
  }
  palette('dark', [36, 35, 33], [244, 238, 226], [70, 69, 67]);
  palette('light', [250, 249, 246], [37, 36, 34], [222, 221, 218]);
}
setDesktopAccent(document.documentElement.dataset.accent);

// The server sends the resolved PC theme after pairing and on each change.
function updateAppearance(message) {
  const match = /^appearance:(light|dark):(#[0-9a-fA-F]{6})$/.exec(message);
  if (!match) return;
  const [, scheme, accent] = match;
  const {dataset} = document.documentElement;
  if (dataset.accent !== accent) setDesktopAccent(accent);
  if (dataset.scheme === scheme) return;
  dataset.scheme = scheme;
  document.querySelector('meta[name="color-scheme"]').content = scheme;
  colourCanvas();
}
