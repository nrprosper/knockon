import { Body, Controller, Get, Param, ParseIntPipe, Post, UseGuards } from '@nestjs/common';
import { Roles } from '../../auth/decorators/roles';
import { RolesGuard } from '../../auth/guards/roles';
import type { Receipt } from '../interfaces/paymentGateway';
import { OrdersService } from '../services/orders';

@Controller('orders')
export class OrdersController {
  constructor(private readonly orders: OrdersService) {}

  @Get(':userId')
  findOne(@Param('userId', ParseIntPipe) userId: number): Receipt | undefined {
    return this.orders.findOne(userId);
  }

  @Post()
  @UseGuards(RolesGuard)
  @Roles('admin', 'cashier')
  place(@Body() body: { userId: number; amount: number }): Receipt {
    return this.orders.place(body.userId, body.amount);
  }
}
