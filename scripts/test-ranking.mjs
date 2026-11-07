// Test script to verify Bug 1 ranking behavior
import assert from "node:assert";

function scoreApp(name, query) {
  const n = name.toLowerCase().trim();
  const q = query.toLowerCase().trim();
  if (!q) return 0;
  if (n === q) return 1000;
  if (n.startsWith(q)) return 800;

  const words = n.split(/[\s\-_\/.]+/);
  for (const w of words) {
    if (w.startsWith(q)) return 600;
  }

  const idx = n.indexOf(q);
  if (idx !== -1) return 400 - Math.min(idx, 50);

  if (words.length > 1) {
    const acronym = words.map((w) => w[0]).join("");
    if (acronym.startsWith(q)) return 300;
  }

  let qIdx = 0;
  let consecutive = 0;
  let maxConsecutive = 0;
  let firstIdx = -1;
  let lastIdx = -1;

  for (let i = 0; i < n.length && qIdx < q.length; i++) {
    if (n[i] === q[qIdx]) {
      if (firstIdx === -1) firstIdx = i;
      lastIdx = i;
      qIdx++;
      consecutive++;
      if (consecutive > maxConsecutive) maxConsecutive = consecutive;
    } else {
      consecutive = 0;
    }
  }

  if (qIdx === q.length) {
    const span = lastIdx - firstIdx + 1;
    return Math.max(50, 100 + maxConsecutive * 15 - span);
  }

  return 0;
}

function rankAppMatches(matches) {
  return [...matches]
    .sort((a, b) => {
      // 1. Pinned apps rank first among matches
      if (a.isPinned !== b.isPinned) return a.isPinned ? -1 : 1;
      // 2. Higher match score
      if (b.score !== a.score) return b.score - a.score;
      // 3. Recently launched tie-breaker for identical scores
      const aRecent = a.recentIdx !== -1;
      const bRecent = b.recentIdx !== -1;
      if (aRecent !== bRecent) return aRecent ? -1 : 1;
      if (aRecent && bRecent && a.recentIdx !== b.recentIdx) return a.recentIdx - b.recentIdx;
      // 4. Alphabetical tie-breaker
      return a.app.name.localeCompare(b.app.name);
    })
    .map((m) => m.app);
}

// Test case from Bug 1 description:
// Launch Command Prompt so it is most recent (recentIdx: 0).
// Query: "man"
// 7-Zip File Manager has "man" at a word start ("Manager") -> score 600.
// Command Prompt has "man" as substring ("Command") -> score ~397.
// 7-Zip File Manager must rank above Command Prompt.

const cmdPrompt = { id: "cmd", name: "Command Prompt" };
const sevenZip = { id: "7zip", name: "7-Zip File Manager" };
const query = "man";

const cmdScore = scoreApp(cmdPrompt.name, query);
const sevenZipScore = scoreApp(sevenZip.name, query);

console.log(`Scores for query '${query}':`);
console.log(`  '${cmdPrompt.name}': ${cmdScore} (substring)`);
console.log(`  '${sevenZip.name}': ${sevenZipScore} (word-prefix)`);

assert(sevenZipScore > cmdScore, "Word-prefix score must be higher than substring score");

const matches = [
  { app: cmdPrompt, score: cmdScore, isPinned: false, recentIdx: 0 },
  { app: sevenZip, score: sevenZipScore, isPinned: false, recentIdx: -1 },
];

const ranked = rankAppMatches(matches);
console.log("\nRanking order:");
ranked.forEach((app, i) => console.log(`  ${i + 1}. ${app.name}`));

assert.strictEqual(ranked[0].id, sevenZip.id, "7-Zip File Manager must rank first");
assert.strictEqual(ranked[1].id, cmdPrompt.id, "Command Prompt must rank second");

// Test Pinned apps rank first
const matchesWithPinned = [
  { app: cmdPrompt, score: cmdScore, isPinned: true, recentIdx: 0 },
  { app: sevenZip, score: sevenZipScore, isPinned: false, recentIdx: -1 },
];
const rankedPinned = rankAppMatches(matchesWithPinned);
assert.strictEqual(rankedPinned[0].id, cmdPrompt.id, "Pinned app must rank first regardless of score");

// Test recency as tie-breaker for identical scores
const appA = { id: "a", name: "App Alpha" };
const appB = { id: "b", name: "App Beta" };
const matchesTie = [
  { app: appB, score: 800, isPinned: false, recentIdx: 0 }, // recent
  { app: appA, score: 800, isPinned: false, recentIdx: -1 }, // not recent
];
const rankedTie = rankAppMatches(matchesTie);
assert.strictEqual(rankedTie[0].id, appB.id, "Recent app must win tie-breaker for identical scores");

console.log("\nAll ranking tests passed successfully!");
