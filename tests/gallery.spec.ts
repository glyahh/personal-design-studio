import { expect, test } from "@playwright/test";

test("the app opens at the welcome screen, enters the gallery, and navigates categories", async ({ page }) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await page.locator('button[data-enter-gallery="true"]').click();
  await expect(page.getByRole("heading", { name: "全部素材", exact: true })).toBeVisible();
  await expect(page.getByText("未连接云端", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "暂无素材" })).toBeVisible();
  await page.getByRole("button", { name: "外部资源库", exact: true }).click();
  await expect(page.getByRole("heading", { name: "外部资源库", exact: true })).toBeVisible();
  expect(requests.every((url) => new URL(url).origin === new URL(page.url()).origin)).toBe(true);
});
