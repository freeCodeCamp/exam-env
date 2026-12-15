import { useCallback, useMemo } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  type QueryClient,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";

import { verifyToken } from "../utils/fetch";
import {
  isTransientApiError,
  retryTransientApiError,
} from "../utils/api-error";
import { identifyUser } from "../utils/sentry";
import { AuthContext } from ".";
import { logUsage } from "../utils/telemetry";

function tokenUserId(token: string): string | undefined {
  try {
    const payload = token.split(".")[1];
    const json = JSON.parse(
      atob(payload.replace(/-/g, "+").replace(/_/g, "/")),
    );
    return typeof json.examEnvironmentAuthorizationToken === "string"
      ? json.examEnvironmentAuthorizationToken
      : undefined;
  } catch {
    return undefined;
  }
}

// Queries whose data does not depend on who is signed in. Every other query
// (exams, attempts, the generated exam) belongs to the user who fetched it.
const USER_AGNOSTIC_QUERY_KEYS = new Set([
  "authorizationToken",
  "compatabilityCheck",
]);

/**
 * Drop every cached query that belongs to the previously signed in user.
 *
 * Query keys are not scoped by user, so without this, a second user logging in
 * on the same machine is served the first user's cached exams, attempts and
 * generated exam - including their in-progress answers and start time.
 */
function removeUserQueries(queryClient: QueryClient) {
  queryClient.removeQueries({
    predicate: (query) =>
      !USER_AGNOSTIC_QUERY_KEYS.has(String(query.queryKey[0])),
  });
}

export const AuthProvider = ({ children }: { children: React.ReactNode }) => {
  const queryClient = useQueryClient();

  // Memoize queryFn to prevent infinite re-fetching
  const tokenQueryFn = useCallback(async () => {
    const token = await invoke<null | string>("get_authorization_token");
    if (token) {
      try {
        await verifyToken(token);
      } catch (e) {
        // A transient API failure says nothing about token validity
        // TanStack Query retries instead of treating the user as logged out.
        if (isTransientApiError(e)) throw e;
        console.error(e);
        logUsage("auth.token_verify", { result: "invalid" });
        return null;
      }
      const userId = tokenUserId(token);
      if (userId) {
        identifyUser(userId);
      }
      logUsage("auth.token_verify", { result: "valid" });
      return token;
    }
    logUsage("auth.token_verify", { result: "absent" });
    return null;
  }, []);

  const token = useQuery({
    queryKey: ["authorizationToken"],
    queryFn: tokenQueryFn,
    // staleTime: Infinity,
    retry: retryTransientApiError,
    refetchOnWindowFocus: false,
  });

  // Mutation to set token in platform storage
  const login = useMutation({
    mutationFn: async (newToken: string) => {
      await verifyToken(newToken);
      await invoke("set_authorization_token", {
        newAuthorizationToken: newToken,
      });
    },
    onSuccess() {
      logUsage("auth.login_success");
      // Login is the only way a (new) user is signed in, so it is where any
      // previous user's data is discarded. Nothing user-scoped is mounted on the
      // login page, so no query refetches with the wrong token as a result.
      removeUserQueries(queryClient);
      // Invalidate and refetch the token query to update context
      token.refetch();
    },
    onError(error) {
      console.error("Failed to verify and store token:", error);
      logUsage("auth.login_failure");
      token.refetch();
    },
    retry: retryTransientApiError,
  });

  // Mutation to remove token from platform storage
  const logout = useMutation({
    mutationFn: async () => {
      await invoke("remove_authorization_token");
    },
    onSuccess() {
      logUsage("auth.logout");
      identifyUser(null);
      // Invalidate and refetch the token query to update context
      token.refetch();
    },
    onError(error) {
      console.error("Failed to remove token:", error);
      token.refetch();
    },
    retry: false,
  });

  const value = useMemo(
    () => ({
      token,
      login,
      logout,
    }),
    [token],
  );

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
};
