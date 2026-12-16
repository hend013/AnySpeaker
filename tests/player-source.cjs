// Load the same scripts as the embedded player, even when Cargo runs from portable/.
const fs = require('node:fs');
const path = require('node:path');
const read = name => fs.readFileSync(path.join(__dirname, '..', name));
const player = name => read('src/player/' + name).toString('utf8');

function page() {
  return player('index.html')
    .replace('{{header_light}}', read('assets/anyspeaker-panel-light.png').toString('base64'))
    .replace('{{header_dark}}', read('assets/anyspeaker-panel.png').toString('base64'))
    .replace(/^\/\* ([a-z]+\.(?:js|css)) \*\/$/gm, (_, file) => player(file));
}

function scripts(html) {
  return Array.from(html.matchAll(/<script>([\s\S]*?)<\/script>/g), match => match[1]).join('\n');
}

// The browser uses classic scripts with a shared scope. Expose the standalone
// codecs and scheduler to Node without starting the DOM or opening a socket.
const audio = Function([
  "'use strict';",
  player('playout.js'), player('lossless.js'), player('music.js'), player('ima.js'),
  'return {Playout, FlacDecoder, MusicDecoder, decodePCM24, decodeIMA, imaSteps: steps};',
].join('\n'))();

module.exports = { read, page, scripts, ...audio };
