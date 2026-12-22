/*
 * Every screen in light and dark, saved to e2e/screens/ for review (not
 * compared pixel by pixel), plus the two flows that matter most.
 */
import { expect, test, type Page } from '@playwright/test';

const SCREENS = ['onboarding', 'disconnected', 'connecting', 'connected', 'error', 'conflict', 'service'] as const;
const THEMES = ['light', 'dark'] as const;

async function open(page: Page, scenario: string, theme: string, locale = 'fr', extra = '') {
  await page.goto(`/?scenario=${scenario}&theme=${theme}&locale=${locale}${extra}`);
  await page.evaluate(() => document.fonts.ready);
}

async function settle(page: Page) {
  // Map flights last about half a second; reduced motion makes them instant.
  await page.waitForTimeout(800);
}

for (const theme of THEMES) {
  for (const scenario of SCREENS) {
    test(`${theme} ${scenario}`, async ({ page }) => {
      await open(page, scenario, theme);
      if (scenario === 'onboarding') {
        await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
      } else {
        await expect(page.getByRole('region', { name: 'État de la connexion' })).toBeVisible();
      }
      await settle(page);
      await page.screenshot({ path: `e2e/screens/${theme}-${scenario}.png` });
    });
  }

  test(`${theme} settings`, async ({ page }) => {
    await open(page, 'connected', theme);
    await page.getByRole('button', { name: 'Réglages' }).click();
    await expect(page.getByRole('dialog')).toBeVisible();
    await settle(page);
    await page.screenshot({ path: `e2e/screens/${theme}-settings.png` });
    // The app section, at the bottom of the sheet.
    await page.getByLabel('Raccourci dans le menu Démarrer').scrollIntoViewIfNeeded();
    await settle(page);
    await page.screenshot({ path: `e2e/screens/${theme}-settings-app.png` });
  });

  test(`${theme} search`, async ({ page }) => {
    await open(page, 'disconnected', theme);
    await page.getByRole('combobox', { name: 'Chercher un lieu' }).fill('am');
    await expect(page.getByRole('option').first()).toBeVisible();
    await settle(page);
    await page.screenshot({ path: `e2e/screens/${theme}-search.png` });
  });
}

test('english connected screen', async ({ page }) => {
  await open(page, 'connected', 'light', 'en');
  await expect(page.getByText('Protected')).toBeVisible();
  await settle(page);
  await page.screenshot({ path: 'e2e/screens/light-connected-en.png' });
});

test('search with the keyboard, then connect in two steps', async ({ page }) => {
  await open(page, 'disconnected', 'light');
  const search = page.getByRole('combobox', { name: 'Chercher un lieu' });
  await search.fill('zurich');
  await search.press('ArrowDown');
  await search.press('Enter');
  const status = page.getByRole('region', { name: 'État de la connexion' });
  await expect(status.getByText('Zurich')).toBeVisible();
  await status.getByRole('button', { name: 'Se connecter' }).click();
  await expect(status.getByText('En route')).toBeVisible();
  await expect(status.getByText('Protégé')).toBeVisible({ timeout: 5000 });
  await expect(status.getByText('adresse Nord')).toBeVisible();
  await status.getByRole('button', { name: 'Couper' }).click();
  await expect(status.getByText('Non protégé')).toBeVisible();
});

test('onboarding rejects a bad token, then accepts a good one', async ({ page }) => {
  await open(page, 'onboarding', 'light');
  const field = page.getByLabel('Jeton d’accès');
  await field.fill('not-a-token-but-long-enough:');
  await page.getByRole('button', { name: 'Continuer' }).click();
  await expect(page.getByRole('alert')).toContainText('Nord refuse ce jeton');
  await field.fill('0123456789abcdef0123456789abcdef');
  await page.getByRole('button', { name: 'Continuer' }).click();
  await expect(page.getByRole('region', { name: 'État de la connexion' })).toBeVisible();
});

test('no network request leaves the page', async ({ page, baseURL }) => {
  const outside: string[] = [];
  const origin = new URL(baseURL ?? '').origin;
  page.on('request', (r) => {
    if (new URL(r.url()).origin !== origin) outside.push(r.url());
  });
  await open(page, 'connected', 'light');
  await settle(page);
  expect(outside).toEqual([]);
});

const PALETTES = ['clay', 'cosmique', 'arcade', 'controle', 'sauge', 'arcenciel'] as const;

for (const palette of PALETTES) {
  for (const theme of THEMES) {
    test(`${theme} ${palette} palette`, async ({ page }) => {
      await open(page, 'connected', theme, 'fr', `&palette=${palette}`);
      await expect(page.getByRole('region', { name: 'État de la connexion' })).toBeVisible();
      await settle(page);
      await page.screenshot({ path: `e2e/screens/palette-${palette}-${theme}.png` });
    });
  }
}

for (const theme of THEMES) {
  test(`${theme} update offer`, async ({ page }) => {
    await open(page, 'connected', theme, 'fr', '&update=1.1.0');
    const dialog = page.getByRole('dialog', { name: 'La version 1.1.0 est disponible' });
    // The check runs once the app has started: give a loaded machine some time.
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(dialog.getByText('A sample fix.')).toBeVisible();
    await settle(page);
    await page.screenshot({ path: `e2e/screens/${theme}-update.png` });
  });
}

test('update installs with its progress', async ({ page }) => {
  await open(page, 'connected', 'light', 'fr', '&update=1.1.0');
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Installer et redémarrer' }).click();
  await expect(dialog.getByRole('progressbar')).toBeVisible();
  await page.screenshot({ path: 'e2e/screens/light-update-progress.png' });
});

test('linux offers the download page instead of installing', async ({ page }) => {
  await open(page, 'connected', 'dark', 'fr', '&update=9.0.0&platform=linux');
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByRole('button', { name: 'Télécharger' })).toBeVisible({ timeout: 15_000 });
  await expect(dialog.getByText('.deb ou .rpm')).toBeVisible();
  await dialog.getByRole('button', { name: 'Télécharger' }).click();
  await expect(dialog).toBeHidden();
});

test('what is new after an update', async ({ page }) => {
  await open(page, 'connected', 'light', 'fr', '&seen=0.9.0');
  const dialog = page.getByRole('dialog', { name: /Farline 1\.0\.1/ });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByText('Version 1.0.0')).toBeVisible();
  await settle(page);
  await page.screenshot({ path: 'e2e/screens/light-news.png' });
  await dialog.getByRole('button', { name: 'C’est noté' }).click();
  await expect(dialog).toBeHidden();
});

test('custom DNS is chosen at once, Nord DNS stays until an address is valid', async ({ page }) => {
  await open(page, 'connected', 'light');
  await page.getByRole('button', { name: 'Réglages' }).click();
  const custom = page.getByRole('radio', { name: /Personnalisés/ });
  await custom.click();
  await expect(custom).toBeChecked();
  await expect(page.getByText('En attendant une adresse valide')).toBeVisible();
  await expect(page.getByRole('textbox', { name: 'Personnalisés' })).toBeFocused();
});
