import { handleRelayResult } from "../../lib/api.js";
import { vercelRoute } from "../../lib/vercel.js";

export default vercelRoute(handleRelayResult);
