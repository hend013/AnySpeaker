// Only derive colours from the desktop fallback. Native accent colours stay
// in CSS, so the browser never has to reveal a device's personalisation.
function setDesktopAccent(hex) {
  if (!/^#[0-9a-f]{6}$/i.test(hex)) return;
  const style = document.documentElement.style;
  const rgb = hex.match(/[0-9a-f]{2}/gi).map(c => parseInt(c, 16));
  const mix = (a, b, t) => a.map((v, i) => Math.round((v * (100 - t) + b[i] * t) / 100));
  function luminance(colour) {
    const [r, g, b] = colour.map(v => {
      v /= 255;
      return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
    });
    return .2126 * r + .7152 * g + .0722 * b;
  }
  const black = [0, 0, 0], white = [255, 255, 255];
  style.setProperty('--desktop-fill', hex);
  const fill = luminance(rgb) + .05;
  style.setProperty('--desktop-on-fill', fill / .05 > 1.05 / fill ? '#000' : '#fff');
  // Match the GTK visualiser and contrast targets in src/palette.rs.
  function palette(mode, canvas, ink, hover) {
    function visible(name, colour, background, ratio) {
      const base = luminance(background) + .05;
      // Preserve the chosen hue unless contrast against the surface is low.
      for (let i = 0; i <= 100; i += 2) {
        const candidate = mix(colour, ink, i);
        const relative = (luminance(candidate) + .05) / base;
        if (Math.max(relative, 1 / relative) >= ratio) {
          style.setProperty('--desktop-' + mode + '-' + name, 'rgb(' + candidate.join(',') + ')');
          break;
        }
      }
    }
    visible('accent', rgb, hover, 4.5);
    visible('left', mix(rgb, black, 18), canvas, 3);
    visible('middle', rgb, canvas, 3);
    visible('right', mix(rgb, white, 28), canvas, 3);
  }
  palette('dark', [36, 35, 33], [244, 238, 226], [70, 69, 67]);
  palette('light', [250, 249, 246], [37, 36, 34], [222, 221, 218]);
}
setDesktopAccent(document.documentElement.dataset.accent);
