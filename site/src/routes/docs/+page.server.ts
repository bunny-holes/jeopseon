import { list } from "#lib/server/documents.js";

export const load = () => ({ documents: list() });
