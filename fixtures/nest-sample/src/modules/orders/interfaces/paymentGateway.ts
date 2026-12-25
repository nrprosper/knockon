export interface Receipt {
  reference: string;
  amount: number;
}

export interface PaymentGateway {
  charge(email: string, amount: number): Receipt;
}
