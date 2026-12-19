import { glance } from "../lib/glance";

/** Runs once on a known website, after a click in the extension's window. */
export default defineUnlistedScript(() => glance());
