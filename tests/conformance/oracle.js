// Calls graphile-migrate's own text functions.
//
// Usage: node oracle.js <package folder>. Reads a JSON array of [name, ...args]
// from the standard input, and writes an array of results: null means an error.
"use strict";
const { createRequire } = require("module");
const { readFileSync } = require("fs");
const { join } = require("path");

const folder = process.argv[2];
const load = createRequire(join(folder, "package.json"));
const { sluggify } = load("./dist/sluggify");
const { calculateHash } = load("./dist/hash");
const migration = load("./dist/migration");
const minify = load("pg-minify");

const functions = {
  slugify: sluggify,
  hash: calculateHash,
  parse(text, strict) {
    const { headers, body } = migration.parseMigrationText("x", text, strict);
    return [Object.entries(headers), body];
  },
  // Parsing then writing back, as `uncommit` does.
  rewrite(text) {
    const { headers, body } = migration.parseMigrationText("x", text, false);
    return migration.serializeMigration(body, headers);
  },
  placeholders(text, placeholders) {
    const settings = { placeholders, databaseOwner: "owner" };
    return migration.generatePlaceholderReplacement(settings, { database: "db" })(text);
  },
  isBlank: (text) => minify(text) === "",
  isSame: (a, b) => minify(a) === minify(b),
};

const calls = JSON.parse(readFileSync(0, "utf8"));
const results = calls.map(([name, ...args]) => {
  try {
    return functions[name](...args);
  } catch {
    return null;
  }
});
process.stdout.write(JSON.stringify(results));
