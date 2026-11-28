-- Human-readable comment / description note on virtual tokens
ALTER TABLE virtual_tokens ADD COLUMN comment TEXT NOT NULL DEFAULT '';
