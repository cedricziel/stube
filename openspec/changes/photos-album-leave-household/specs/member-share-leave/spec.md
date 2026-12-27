# Spec Delta

## ADDED Requirements

### Requirement: A member leaves a household share

For an object type that allows it, a member who is not a guest SHALL leave a share with the household over `POST /api/v1/shares/{id}/leave`, answering 204. From then on that share SHALL grant this member nothing, in every permission check, object list, search and share listing. It SHALL grant every other member what it granted before. The member's other grants SHALL stand. A repeated request SHALL answer 204.

#### Scenario: One member leaves

- **WHEN** member B leaves the household share of an object shared with everyone
- **THEN** B gets 404 for it, B's lists, search and `shares?with=me` do not hold it, and member C reads it as before

#### Scenario: Nothing else lets B share

- **WHEN** B held `share` on the object only through the household share and leaves it
- **THEN** B can neither list, make, change nor remove the object's shares

#### Scenario: Another grant stands

- **WHEN** B holds the object through a share by name and leaves the household share
- **THEN** B still reads it, with the role of the named share

#### Scenario: Shared by name afterwards

- **WHEN** B left the household share and the owner then shares the object with B by name
- **THEN** B reads it

#### Scenario: Shared with the household again

- **WHEN** the household share is removed and a new one is made
- **THEN** B reads the object again

#### Scenario: The role changes

- **WHEN** the owner changes the role of a household share B left
- **THEN** it still grants B nothing

#### Scenario: A member who joins later

- **WHEN** C joins after B left
- **THEN** C reads the object

#### Scenario: Leaving the household and returning

- **WHEN** B leaves the household and becomes a member again
- **THEN** the household share grants B as it grants any member

#### Scenario: Clients resynchronise

- **WHEN** B leaves the share
- **THEN** the household's access epoch moves, so B's clients drop what they hold

#### Scenario: Another household

- **WHEN** B, who is a member of two households, leaves a share in one
- **THEN** nothing changes for B or anyone in the other

#### Scenario: Everyone else is untouched

- **WHEN** B leaves
- **THEN** every other member's lists, searches and reads answer as they did before

### Requirement: Only a member's own way out

The request SHALL change nothing for anyone but the caller.

#### Scenario: Not reached by the share

- **WHEN** a guest, a member of another household or an account the share does not reach names its id
- **THEN** the answer is 404 `urn:stube:problem:not-found` and nothing changes

#### Scenario: Not a household share that can be left

- **WHEN** the id is a share by name, or of a type that does not allow leaving
- **THEN** the answer is 400 `urn:stube:problem:validation` and nothing changes

#### Scenario: The object's owner

- **WHEN** the owner of the object calls the route for its household share
- **THEN** the answer is 400 `urn:stube:problem:validation`, nothing is recorded and the owner reads and shares the object as before

#### Scenario: A share link

- **WHEN** a share-link principal calls the route
- **THEN** the answer is 403 `urn:stube:problem:forbidden`
