import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { expect, test } from "vitest";
import { setBridge, type Settings } from "./bridge";
import { mock, view } from "./mock";
import { SettingsWindow } from "./settings";

async function show(empty = false) {
  const m = mock(view(), empty);
  setBridge(m);
  render(<SettingsWindow />);
  await screen.findByRole("heading", { level: 1 });
  const saved = () => m.calls.filter((c) => c[0] === "save_settings").at(-1)?.[1]?.settings as Settings;
  return { m, user: userEvent.setup(), saved };
}

test("first run goes from an address to watching", async () => {
  const { m, user, saved } = await show(true);
  await user.type(screen.getByLabelText("Your Azure DevOps address"), "https://dev.azure.com/contoso");
  await user.click(screen.getByRole("button", { name: "Next" }));
  await user.click(await screen.findByLabelText("An access token"));
  await user.type(screen.getByLabelText("Access token"), "typed-secret");
  await user.click(screen.getByRole("button", { name: "Next" }));
  expect(((await screen.findByLabelText("Payments")) as HTMLInputElement).checked).toBe(true);
  expect(document.body.innerHTML).not.toContain("typed-secret");
  await user.click(screen.getByLabelText("Platform"));
  await user.click(screen.getByRole("button", { name: "Next" }));
  await user.click(await screen.findByLabelText(/Every active PR \(7 right now\)/));
  await user.click(screen.getByRole("button", { name: "Save and start watching" }));
  await screen.findByRole("heading", { name: "Yepbar is watching" });
  const s = saved();
  expect([s.accounts.length, s.sources.map((x) => x.project), s.rules.scope, s.app.startAtSignIn]).toEqual([1, ["Payments", "Platform"], "all", true]);
  expect(JSON.stringify(s)).not.toContain("typed-secret");
  await user.click(screen.getByRole("button", { name: "Send a test notification" }));
  expect(m.calls.some((c) => c[0] === "test_notification")).toBe(true);
  await user.click(screen.getByRole("button", { name: "Finish" }));
  expect(screen.getByRole("navigation", { name: "Settings pages" })).toBeTruthy();
});

test("organizations from the Azure CLI can be picked, or another pasted", async () => {
  const { m, user } = await show(true);
  expect((await screen.findByText(/To choose from a list instead/)).textContent).toContain("az login");
  m.answers.organizations = () => ["contoso", "fabrikam"];
  await user.click(screen.getByRole("button", { name: "Look again" }));
  expect(((await screen.findByLabelText("contoso")) as HTMLInputElement).checked).toBe(true);
  expect(screen.queryByLabelText("Your Azure DevOps address")).toBeNull();
  await user.click(screen.getByLabelText("Another one"));
  expect((screen.getByLabelText("Your Azure DevOps address") as HTMLInputElement).value).toBe("");
  await user.click(screen.getByLabelText("fabrikam"));
  await user.click(screen.getByRole("button", { name: "Next" }));
  expect(m.calls.find((c) => c[0] === "read_address")?.[1]).toEqual({ text: "fabrikam" });
  await screen.findByRole("group", { name: "Sign in with" });
  await user.click(screen.getByRole("button", { name: "Back" }));
  expect(((await screen.findByLabelText("fabrikam")) as HTMLInputElement).checked).toBe(true);
});

test("a list that arrives late doesn't replace what is being typed", async () => {
  const m = mock(view(), true);
  let arrive = (_: string[]) => {};
  m.answers.organizations = () => new Promise<string[]>((ok) => { arrive = ok; });
  setBridge(m);
  render(<SettingsWindow />);
  const user = userEvent.setup();
  const field = (await screen.findByLabelText("Your Azure DevOps address")) as HTMLInputElement;
  await user.type(field, "https://dev");
  arrive(["contoso"]);
  await screen.findByLabelText("contoso");
  expect(field.value).toBe("https://dev");
  expect(document.activeElement).toBe(field);
  expect((screen.getByLabelText("Another one") as HTMLInputElement).checked).toBe(true);
});

test("a failed sign-in stays on that step and says why", async () => {
  const { m, user } = await show(true);
  m.answers.connect = () => Promise.reject("The Azure CLI isn't signed in. Run: az login");
  await user.type(screen.getByLabelText("Your Azure DevOps address"), "contoso{Enter}");
  await user.click(await screen.findByRole("button", { name: "Next" }));
  expect((await screen.findByRole("alert")).textContent).toContain("az login");
  expect(screen.getByLabelText("An access token")).toBeTruthy();
});

test("a source's own rule is marked, and clearing it follows the general one", async () => {
  const { user, saved } = await show();
  await user.click(screen.getByRole("button", { name: "Sources" }));
  await user.click(screen.getByText("Payments"));
  expect((screen.getByLabelText("Every active PR") as HTMLInputElement).checked).toBe(true);
  await user.click(screen.getByRole("button", { name: "Use the general rule" }));
  expect((screen.getByLabelText("Every active PR") as HTMLInputElement).checked).toBe(false);
  await user.click(screen.getByLabelText("Delete the source branch when the PR doesn't say"));
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(saved().sources[0]!.rules).toEqual({ deleteSourceBranch: true }));
});

test("lists are typed one per line", async () => {
  const { user, saved } = await show();
  await user.click(screen.getByRole("button", { name: "Rules" }));
  await user.type(screen.getByLabelText("Promotions"), "dev -> test{Enter}test -> main{Enter}");
  const keep = screen.getByLabelText("Branches never to delete");
  await user.clear(keep);
  await user.type(keep, "main{Enter}{Enter}release/*");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(saved().rules.promotionPairs).toEqual([["dev", "test"], ["test", "main"]]));
  expect(saved().rules.protectedBranches).toEqual(["main", "release/*"]);
});

test("removing an account takes its sources with it, after asking", async () => {
  const { user, saved } = await show();
  await user.click(screen.getByRole("button", { name: "Remove…" }));
  await user.click(screen.getByRole("button", { name: "Remove" }));
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect([saved().accounts, saved().sources]).toEqual([[], []]));
});

test("a refused save keeps what was typed", async () => {
  const { m, user } = await show();
  m.answers.save_settings = () => Promise.reject("Check at least 15 seconds apart.");
  await user.click(screen.getByRole("button", { name: "General" }));
  await user.click(screen.getByLabelText("Dark"));
  await user.click(screen.getByRole("button", { name: "Save" }));
  expect((await screen.findByRole("alert")).textContent).toContain("15 seconds");
  expect((screen.getByLabelText("Dark") as HTMLInputElement).checked).toBe(true);
});

test("every page is free of faults a tool can find", async () => {
  const { user } = await show();
  for (const name of ["Accounts", "Sources", "Rules", "Notifications", "General", "About"]) {
    await user.click(within(screen.getByRole("navigation")).getByRole("button", { name }));
    const found = await axe.run(document.body, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
    expect(found.violations.map((v) => `${name} ${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
  }
});
