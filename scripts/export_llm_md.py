#!/usr/bin/env python3
"""Export the MangoBox repository source code into a single Markdown file for LLM analysis."""

import os
import subprocess
import sys

SKIP_FILES = {
    "Cargo.lock",
    "web/package-lock.json",
    "mangobox-llm-export.md",
    "LICENSE",
}

EXT_LANG = {
    ".rs": "rust",
    ".sql": "sql",
    ".toml": "toml",
    ".ts": "ts",
    ".tsx": "tsx",
    ".js": "js",
    ".json": "json",
    ".css": "css",
    ".html": "html",
    ".yml": "yaml",
    ".yaml": "yaml",
    ".md": "markdown",
    ".py": "python",
    ".sh": "bash",
    ".example": "dotenv",
}


def lang_for(path: str) -> str:
    base = os.path.basename(path)
    if base == "Dockerfile":
        return "dockerfile"
    if base in (".gitignore", ".dockerignore"):
        return "gitignore"
    if base == ".env.example":
        return "dotenv"
    _, ext = os.path.splitext(path)
    return EXT_LANG.get(ext, "")


def main() -> None:
    root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
    out_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(root, "mangobox-llm-export.md")

    tracked = subprocess.check_output(["git", "-C", root, "ls-files"], text=True).splitlines()
    included = [
        f
        for f in sorted(set(tracked))
        if f not in SKIP_FILES and not f.startswith("web/dist/assets/")
    ]

    with open(out_path, "w", encoding="utf-8") as out:
        out.write("# MangoBox — Full Codebase Export for LLM Analysis\n\n")
        out.write("Repository: `https://github.com/perdub/mangobox`  \n")
        out.write(
            f"Files included: {len(included)} "
            "(lockfiles `Cargo.lock` and `web/package-lock.json` excluded for conciseness).\n\n"
        )
        out.write("## File Index\n\n")
        for f in included:
            out.write(f"- `{f}`\n")
        out.write("\n---\n\n")

        for f in included:
            full = os.path.join(root, f)
            with open(full, "r", encoding="utf-8") as fh:
                content = fh.read()
            lang = lang_for(f)
            fence = "````" if "```" in content else "```"
            out.write(f"## `{f}`\n\n{fence}{lang}\n{content}")
            if not content.endswith("\n"):
                out.write("\n")
            out.write(f"{fence}\n\n")

    size_kb = os.path.getsize(out_path) / 1024.0
    print(f"Exported {len(included)} files to {out_path} ({size_kb:.1f} KB)")


if __name__ == "__main__":
    main()
