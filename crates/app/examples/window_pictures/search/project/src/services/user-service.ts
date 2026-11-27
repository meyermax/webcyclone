export async function loadUser(id: string) {
  const response = await fetch(`/api/user/${id}`);
  return response.json();
}
