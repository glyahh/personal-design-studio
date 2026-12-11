import { expect, test, type Locator, type Page } from "@playwright/test";

async function openAgent(page: Page) {
  await page.addInitScript(() => {
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: "main" } },
        transformCallback: () => 1,
        async invoke(command: string, args: {
          key: string; value: string; files: Record<string, string>; entry: { name: string };
        }) {
          if (command === "save_record") {
            localStorage.setItem("saved", JSON.stringify([{ ...args.entry, revision: "saved" }]));
          }
          if (command === "read_library" || command === "save_record") {
            return {
              items: JSON.parse(localStorage.getItem("saved") ?? "[]"),
              migrationDone: true,
              syncMode: "off",
            };
          }
          if (command === "generate_component") {
            localStorage.setItem("sent", "true");
            return "<html><body>Generated</body></html>";
          }
          if (command === "read_setting") return localStorage.getItem(args.key);
          if (command === "save_setting") return localStorage.setItem(args.key, args.value);
          if (command === "load_custom_names") return {};
          if (command === "preview_draft")
            return {
              session: crypto.randomUUID(),
              url: "data:text/html;charset=utf-8;base64," + args.files["src/entry.html"],
            };
          if (command.endsWith("|listen")) return 1;
        },
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
    });
  });
  await page.goto("/#/agent");
  await expect(page.getByRole("textbox", { name: "制作要求" })).toBeEnabled();
}

async function checkMouseFocus(field: Locator) {
  await field.click();
  await expect(field).toBeFocused();
  const fieldStyle = await field.evaluate((el) => {
    const style = getComputedStyle(el);
    return { outline: style.outlineStyle, resize: style.resize };
  });
  expect.soft(fieldStyle).toEqual({ outline: "none", resize: "none" });
}

test("text controls keep normal mouse focus without a resize grip or surrounding ring", async ({ page }) => {
  await openAgent(page);
  await checkMouseFocus(page.getByRole("textbox", { name: "制作要求" }));
  await expect.soft(page.locator(".composer")).toHaveCSS("outline-style", "none");
  await page.keyboard.press("Tab");
  const attach = page.getByRole("button", { name: "添加参考文件" });
  await expect(attach).toBeFocused();
  await expect(attach).not.toHaveCSS("outline-style", "none");
  await page.getByRole("button", { name: "编辑 HTML" }).click();
  await checkMouseFocus(page.getByRole("textbox", { name: "HTML 源码" }));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "制作偏好" }).click();
  await checkMouseFocus(page.locator("dialog textarea"));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "参考链接" }).click();
  await checkMouseFocus(page.locator('dialog input[type="url"]'));
});

test("settings show controls and current state without permanent instruction paragraphs", async ({ page }) => {
  await openAgent(page);
  await page.getByTitle("模型设置").click();
  const settings = page.getByRole("dialog");
  await expect(settings.getByRole("button", { name: "保存设置" })).toBeEnabled();
  await expect.soft(settings.locator("p:not([role])")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "同步设置" }).click();
  await expect(settings.getByRole("button", { name: "立即同步" })).toBeVisible();
  await expect(settings.locator(".library-muted")).toHaveCount(0);
});

test("applied tone follows the preview through edits, history and reopening", async ({ page }) => {
  await openAgent(page);
  await page.getByRole("button", { name: "编辑 HTML" }).click();
  await page.getByRole("textbox", { name: "HTML 源码" }).fill(
    "<html><head><style>p{color:teal}</style></head><body><p>Sample</p></body></html>",
  );
  await page.getByRole("button", { name: "预览草稿" }).click();
  const body = page.frameLocator('iframe[title="草稿预览"]').locator("body");
  const sliders = page.getByRole("slider");
  const outputs = page.locator(".sliders output");
  const brief = page.getByRole("textbox", { name: "制作要求" });
  const apply = page.getByRole("button", { name: "应用微调" });
  await expect(body).toHaveText("Sample");
  await brief.fill("保留这句话");
  await sliders.nth(0).fill("30");
  await sliders.nth(1).fill("120");
  await sliders.nth(2).fill("180");
  await apply.click();
  await expect(body).toHaveCSS("filter", "hue-rotate(30deg) saturate(1.2) brightness(1.8)");
  await expect(outputs).toHaveText(["30°", "120%", "180%"]);
  await expect(brief).toHaveValue("保留这句话");
  await apply.click();
  await expect(page.getByText("草稿 v2", { exact: true })).toBeVisible();
  await sliders.nth(2).fill("135");
  await apply.click();
  await expect(body).toHaveCSS("filter", "hue-rotate(30deg) saturate(1.2) brightness(1.35)");
  await expect(body.locator("p")).toHaveCSS("color", "rgb(0, 128, 128)");
  await page.reload();
  await expect(outputs).toHaveText(["30°", "120%", "135%"]);
  await page.getByRole("button", { name: "版本", exact: true }).click();
  await page.getByRole("button", { name: /^v2 / }).click();
  await expect(outputs).toHaveText(["30°", "120%", "180%"]);
  await expect(body).toHaveCSS("filter", "hue-rotate(30deg) saturate(1.2) brightness(1.8)");
  await sliders.nth(0).fill("0");
  await sliders.nth(1).fill("100");
  await sliders.nth(2).fill("100");
  await apply.click();
  await expect(body).toHaveCSS("filter", "none");
  await expect(body.locator("p")).toHaveCSS("color", "rgb(0, 128, 128)");
});

test("only explicit approval sends a request or adds a draft to an empty library", async ({ page }) => {
  await openAgent(page);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button("组件库").click();
  await expect(page.getByRole("heading", { name: "暂无素材" })).toBeVisible();
  await expect(page.locator("article.asset-card")).toHaveCount(0);
  await button("Agent").click();
  await page.getByRole("textbox", { name: "制作要求" }).fill("生成测试按钮");
  await button("生成草稿").click();
  await expect(page.getByRole("dialog", { name: "确认发送" })).toBeVisible();
  await page.keyboard.press("Escape");
  expect(await page.evaluate(() => localStorage.getItem("sent"))).toBeNull();
  await button("生成草稿").click();
  await button("同意发送并制作").click();
  await expect(page.frameLocator('iframe[title="草稿预览"]').locator("body")).toHaveText("Generated");
  await button("确认入库").click();
  await page.keyboard.press("Escape");
  await button("组件库").click();
  await expect(page.getByRole("heading", { name: "暂无素材" })).toBeVisible();
  await button("Agent").click();
  await button("确认入库").click();
  await page.getByLabel("组件名称").fill("确认的组件");
  await button("另存到组件库").click();
  await expect(page.locator("article.asset-card")).toHaveCount(1);
  await expect(page.locator("article.asset-card h3")).toHaveText("确认的组件");
});
