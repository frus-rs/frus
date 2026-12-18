// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

// The SVG pictures page (scripts/svg-pictures/) in WebKit, the engine of Safari, through
// Playwright, at scale 1: saves the screenshot `svg-pictures-check.py png` compares
// (milestone 974).
//
//     npm i playwright && npx playwright install --with-deps webkit
//     node scripts/svg-pictures-webkit.mjs http://localhost:8080/index.html page.png
//     python3 scripts/svg-pictures-check.py png page.png <refs> 160 0 0
import { webkit } from 'playwright';

const [url, out] = process.argv.slice(2);
if (!url || !out) {
  console.error('usage: node svg-pictures-webkit.mjs <page url> <screenshot.png>');
  process.exit(2);
}
const browser = await webkit.launch();
try {
  const page = await browser.newPage({ viewport: { width: 1000, height: 520 }, deviceScaleFactor: 1 });
  await page.goto(url);
  // The pictures are drawn once the status over the canvas is hidden; then a few frames.
  await page.waitForFunction(() => document.getElementById('status')?.hidden, null, { timeout: 60000 });
  await page.waitForTimeout(3000);
  console.log(await page.evaluate(() => navigator.userAgent));
  // A canvas drawn through WebGPU gives no WebGL 2 context; one drawn through WebGL 2 gives its own.
  console.log(await page.evaluate(() =>
    document.querySelector('canvas').getContext('webgl2') ? 'drawn through WebGL 2' : 'drawn through WebGPU'));
  await page.screenshot({ path: out });
} finally {
  await browser.close();
}
