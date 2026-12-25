import { Injectable } from '@nestjs/common';
import { formatMoney } from '@common/money';
import { PaymentGateway, Receipt } from '../interfaces/paymentGateway';

@Injectable()
export class CardGateway implements PaymentGateway {
  charge(email: string, amount: number): Receipt {
    return { reference: `card:${email}:${formatMoney(amount)}`, amount };
  }
}
