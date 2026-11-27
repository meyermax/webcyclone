import { loadUser } from "../services/user-service";

export function useUser(id: string) {
  return loadUser(id); // user of the page
}
