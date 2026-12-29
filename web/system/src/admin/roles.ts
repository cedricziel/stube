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

/** The roles `caller` may grant, as options named by `labels`. */
export const roleOptions = (
  caller: string,
  labels: Readonly<Record<Role, string>>,
) => grantable(caller).map((value) => ({ value, label: labels[value] }));
