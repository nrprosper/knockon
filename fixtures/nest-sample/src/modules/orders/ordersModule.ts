import { Module } from '@nestjs/common';
import { UsersModule } from '../users';
import { ORDER_LIMIT, PAYMENT_GATEWAY } from './constants/tokens';
import { OrdersController } from './controllers/orders';
import { CardGateway } from './services/cardGateway';
import { OrdersService } from './services/orders';

@Module({
  imports: [UsersModule],
  controllers: [OrdersController],
  providers: [
    OrdersService,
    { provide: PAYMENT_GATEWAY, useClass: CardGateway },
    { provide: ORDER_LIMIT, useFactory: () => 500_000 },
  ],
})
export class OrdersModule {}
