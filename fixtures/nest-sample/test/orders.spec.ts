import { PaymentGateway } from 'src/modules/orders/interfaces/paymentGateway';
import { OrdersService } from 'src/modules/orders/services/orders';
import { UsersService } from 'src/modules/users';

class FakeGateway implements PaymentGateway {
  charge(email: string, amount: number) {
    return { reference: `fake:${email}`, amount };
  }
}

describe('OrdersService', () => {
  it('charges the email of the user', () => {
    const users = new UsersService();
    const user = users.create({ email: 'a@example.com', role: 'viewer' });
    const orders = new OrdersService(users, new FakeGateway(), 1000);

    expect(orders.place(user.id, 500).reference).toBe('fake:a@example.com');
    expect(orders.findOne(user.id)?.amount).toBe(500);
  });
});
