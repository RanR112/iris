import { handleRelayResult } from "../../lib/api";
import { vercelRoute } from "../../lib/vercel";

export default vercelRoute(handleRelayResult);
