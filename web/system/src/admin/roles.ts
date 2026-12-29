/** Household roles and who may grant them (identity spec `accounts`, "Membership roles"). */
export type Role = "owner" | "admin" | "member" | "guest";

/** The roles `caller` may grant, which are also the memberships it may change or remove. */
export function grantable(caller: string): Role[] {
  if (caller === "owner") return ["owner", "admin", "member", "guest"];
  if (caller === "admin") return ["member", "guest"];
  return [];
}

/** Owners and admins, the roles that may use Admin. */
export const canAdmin = (role: string) => grantable(role).length > 0;

/** `role` in the words of `labels`; one this client does not know stays as the server names it. */
export const roleName = (
  role: string,
  labels: Readonly<Record<Role, string>>,
): string => (Object.hasOwn(labels, role) ? labels[role as Role] : role);

/** The roles `caller` may grant, as options named by `labels`. */
export const roleOptions = (
  caller: string,
  labels: Readonly<Record<Role, string>>,
) => grantable(caller).map((value) => ({ value, label: labels[value] }));
