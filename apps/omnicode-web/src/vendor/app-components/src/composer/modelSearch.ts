export interface ModelSearchFields {
  readonly id: string;
  readonly model: string;
  readonly provider: string;
  readonly displayName?: string;
}

export function modelMatchesQuery(
  model: ModelSearchFields,
  query: string,
  providerLabel: string,
): boolean {
  const q = query.trim().toLowerCase();
  if (q === '') return true;
  return [model.displayName ?? model.model, model.model, model.provider, model.id, providerLabel]
    .join('\n')
    .toLowerCase()
    .includes(q);
}
