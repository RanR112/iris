import { handleHealthRequest } from "../lib/api";

const route = {
  async fetch(request: Request): Promise<Response> {
    return handleHealthRequest(request);
  },
};

export default route;
