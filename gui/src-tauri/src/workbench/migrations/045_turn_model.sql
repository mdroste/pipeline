-- The model a ChatGPT turn was sent with. Its answers carry the model in their
-- payload, as Claude and API answers do, so a saved answer can name its model.
ALTER TABLE turns ADD COLUMN model TEXT;
