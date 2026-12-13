import { error } from "@sveltejs/kit";
import { article } from "#lib/server/documents.js";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ params }) => {
  const document = article(params.slug);
  if (!document) error(404);
  return { document, changelog: params.slug === "changelog" };
};
