import { PageMedia, shared } from "../lib/engine";

/** Runs once in the page the user acted on. Its result goes to the extension. */
export default defineUnlistedScript(() => shared.udmMedia?.summary() ?? new PageMedia().once());
