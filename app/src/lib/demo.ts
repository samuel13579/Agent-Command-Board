import { api } from "./api";
import { app, fail, refreshBoards, toast, usableAgents } from "./state.svelte";

export const TEST_TASKS = {
  solo: "First test: create a file hello.md in the project with one line saying which agent and model you are, then post done on the board.",
  team: "Team test: one of you writes add.py with a function add(a, b); the other writes test_add.py with three tests for it. Agree who does which on the board first, then both post done.",
  question: "Test questions: ask me (the human) on the board which colour I like best, wait for my answer, then write it into colour.md and post done.",
};

/** Makes your first board (a folder in the boards folder) and opens it with a test task typed in. */
export async function startDemo(kind: keyof typeof TEST_TASKS = "solo", boardName = "") {
  try {
    const name = await api.demoSetup(boardName);
    await refreshBoards();
    app.board = name;
    app.view = "board";
    app.prefillTask = TEST_TASKS[kind];
    const n = usableAgents().length;
    toast(n ? `Board ${name} ready. Pick an agent on the right and press Dispatch.` : `Board ${name} ready, but no coding agent was found: install one from Models & agents.`, n ? "ok" : "warn", undefined, 9000);
  } catch (e) {
    fail(e);
  }
}
