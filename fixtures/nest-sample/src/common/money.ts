export function formatMoney(amount: number, currency = 'RWF'): string {
  return `${currency} ${amount.toLocaleString('en')}`;
}
