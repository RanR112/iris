import { handleRelayPoll } from "../../lib/api.js";
import { vercelRoute } from "../../lib/vercel.js";

export default vercelRoute(handleRelayPoll);
