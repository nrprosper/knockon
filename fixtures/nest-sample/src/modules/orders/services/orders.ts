import { Inject, Injectable } from '@nestjs/common';
import { formatMoney } from 'src/common';
import { UsersService } from 'src/modules/users';
import { ORDER_LIMIT, PAYMENT_GATEWAY } from '../constants/tokens';
import type { PaymentGateway, Receipt } from '../interfaces/paymentGateway';

@Injectable()
export class OrdersService {
  private readonly receipts = new Map<number, Receipt>();

  constructor(
    private readonly users: UsersService,
    @Inject(PAYMENT_GATEWAY) private readonly gateway: PaymentGateway,
    @Inject(ORDER_LIMIT) private readonly limit: number,
  ) {}

  place(userId: number, amount: number): Receipt {
    if (amount > this.limit) throw new Error(`Over the limit of ${formatMoney(this.limit)}`);
    const receipt = this.gateway.charge(this.users.findOne(userId).email, amount);
    this.receipts.set(userId, receipt);
    return receipt;
  }

  findOne(userId: number): Receipt | undefined {
    return this.receipts.get(userId);
  }
}
